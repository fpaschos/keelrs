//! The SQLite store: one row per stream holds its lease and head, one row
//! per event; each lease operation is one conditional statement on the
//! database's clock, and each append one `BEGIN IMMEDIATE` transaction.

use std::path::Path;
use std::time::Duration;

use sqlx::SqlitePool;
use sqlx::sqlite::{SqliteConnectOptions, SqliteJournalMode};
use uuid::fmt::Hyphenated;

use super::{Epoch, EventId, Result, Seq, StoreBackend, StoreError, StoredEvent, fenced, held};
use crate::InstanceId;

/// Streams and their events in one SQLite file.
#[derive(Debug)]
pub(super) struct Sqlite {
    pool: SqlitePool,
}

impl Sqlite {
    /// Opens the file at `path`, creating it if missing, and applies the
    /// migrations it does not have yet.
    pub(super) async fn open(path: &Path) -> Result<Self> {
        let options = SqliteConnectOptions::new()
            .filename(path)
            .create_if_missing(true)
            .journal_mode(SqliteJournalMode::Wal);
        // busy_timeout stays sqlx's 5 s; synchronous stays SQLite's FULL.
        let pool = SqlitePool::connect_with(options).await.map_err(failed)?;
        let mut migrator = sqlx::migrate!("migrations/sqlite");
        migrator.dangerous_set_table_name("keelrs_migrations");
        migrator.run(&pool).await.map_err(failed)?;
        Ok(Self { pool })
    }
}

// Each query inlines "now" on the database's clock, ms since the Unix epoch:
// CAST(unixepoch('subsec') * 1000 AS INTEGER).

#[async_trait::async_trait]
impl StoreBackend for Sqlite {
    async fn acquire(&self, agent: &str, instance: &InstanceId, ttl: Duration) -> Result<Epoch> {
        let instance_str = instance.as_str();
        let ttl = millis(ttl)?;
        let epoch = sqlx::query_scalar!(
            r#"INSERT INTO keelrs_streams (agent, instance, epoch, head, expires_at)
               VALUES ($1, $2, 1, 0, CAST(unixepoch('subsec') * 1000 AS INTEGER) + $3)
               ON CONFLICT (agent, instance) DO UPDATE
                 SET epoch = keelrs_streams.epoch + 1,
                     expires_at = CAST(unixepoch('subsec') * 1000 AS INTEGER) + $3
                 WHERE keelrs_streams.expires_at IS NULL
                    OR keelrs_streams.expires_at <= CAST(unixepoch('subsec') * 1000 AS INTEGER)
               RETURNING epoch AS "epoch!""#,
            agent,
            instance_str,
            ttl,
        )
        .fetch_optional(&self.pool)
        .await
        .map_err(failed)?;
        match epoch {
            Some(epoch) => Ok(Epoch::new(unsigned(epoch)?)),
            None => Err(held(agent, instance)),
        }
    }

    async fn renew(
        &self,
        agent: &str,
        instance: &InstanceId,
        epoch: Epoch,
        ttl: Duration,
    ) -> Result<()> {
        let instance_str = instance.as_str();
        let epoch = signed(epoch.get())?;
        let ttl = millis(ttl)?;
        let renewed = sqlx::query!(
            "UPDATE keelrs_streams
                SET expires_at = CAST(unixepoch('subsec') * 1000 AS INTEGER) + $4
              WHERE agent = $1 AND instance = $2 AND epoch = $3 AND expires_at IS NOT NULL",
            agent,
            instance_str,
            epoch,
            ttl,
        )
        .execute(&self.pool)
        .await
        .map_err(failed)?
        .rows_affected();
        if renewed == 0 {
            return Err(fenced(agent, instance));
        }
        Ok(())
    }

    async fn release(&self, agent: &str, instance: &InstanceId, epoch: Epoch) -> Result<()> {
        let instance_str = instance.as_str();
        let epoch = signed(epoch.get())?;
        // A stale epoch matches no row: a no-op.
        sqlx::query!(
            "UPDATE keelrs_streams SET expires_at = NULL
              WHERE agent = $1 AND instance = $2 AND epoch = $3",
            agent,
            instance_str,
            epoch,
        )
        .execute(&self.pool)
        .await
        .map_err(failed)?;
        Ok(())
    }

    async fn read(
        &self,
        agent: &str,
        instance: &InstanceId,
        after: Seq,
    ) -> Result<Vec<StoredEvent>> {
        let instance_str = instance.as_str();
        let after = signed(after.get())?;
        let rows = sqlx::query!(
            r#"SELECT id AS "id: Hyphenated", seq, dispatch AS "dispatch: Hyphenated",
                      type AS kind, at, event AS "event: serde_json::Value"
                 FROM keelrs_events
                WHERE agent = $1 AND instance = $2 AND seq > $3
                ORDER BY seq"#,
            agent,
            instance_str,
            after,
        )
        .fetch_all(&self.pool)
        .await
        .map_err(failed)?;
        rows.into_iter()
            .map(|row| {
                Ok(StoredEvent {
                    id: EventId(row.id.into_uuid()),
                    agent: agent.to_owned(),
                    instance: instance.clone(),
                    seq: Seq::new(unsigned(row.seq)?),
                    dispatch: row.dispatch.map(|d| d.into_uuid().into()),
                    at: unsigned(row.at)?,
                    kind: row.kind,
                    event: row.event,
                })
            })
            .collect()
    }

    async fn append(
        &self,
        agent: &str,
        instance: &InstanceId,
        epoch: Epoch,
        expected: Seq,
        events: &[StoredEvent],
    ) -> Result<()> {
        let instance_str = instance.as_str();
        let epoch = signed(epoch.get())?;
        let expected_seq = signed(expected.get())?;
        let head_after = signed(expected.get().saturating_add(events.len() as u64))?;
        let mut tx = self
            .pool
            .begin_with("BEGIN IMMEDIATE")
            .await
            .map_err(failed)?;
        let moved = sqlx::query!(
            "UPDATE keelrs_streams SET head = $1
              WHERE agent = $2 AND instance = $3 AND epoch = $4 AND head = $5",
            head_after,
            agent,
            instance_str,
            epoch,
            expected_seq,
        )
        .execute(&mut *tx)
        .await
        .map_err(failed)?
        .rows_affected();
        if moved == 0 {
            // Dropping `tx` rolls it back.
            return Err(fenced(agent, instance));
        }
        for e in events {
            let id = e.id.0.hyphenated();
            let seq = signed(e.seq.get())?;
            let dispatch = e.dispatch.map(|d| uuid::Uuid::from(d).hyphenated());
            let at = signed(e.at)?;
            sqlx::query!(
                "INSERT INTO keelrs_events (agent, instance, seq, id, dispatch, type, at, event)
                 VALUES ($1, $2, $3, $4, $5, $6, $7, $8)",
                agent,
                instance_str,
                seq,
                id,
                dispatch,
                e.kind,
                at,
                e.event,
            )
            .execute(&mut *tx)
            .await
            .map_err(failed)?;
        }
        tx.commit().await.map_err(failed)
    }
}

/// `n` as SQLite's INTEGER; a value past `i64::MAX` fails the store.
fn signed(n: u64) -> Result<i64> {
    i64::try_from(n).map_err(failed)
}

/// An INTEGER read back; a negative one fails the store.
fn unsigned(n: i64) -> Result<u64> {
    u64::try_from(n).map_err(failed)
}

/// `ttl` in ms, as SQLite's INTEGER.
fn millis(ttl: Duration) -> Result<i64> {
    i64::try_from(ttl.as_millis()).map_err(failed)
}

fn failed(error: impl std::fmt::Display) -> StoreError {
    StoreError::Failed {
        reason: error.to_string(),
    }
}
