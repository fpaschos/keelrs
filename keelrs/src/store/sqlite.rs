//! The SQLite store: one row per stream holds its lease and head, one row
//! per event; each lease operation is one conditional statement on the
//! database's clock, and each append one `BEGIN IMMEDIATE` transaction
//! with one multi-row `INSERT`.
//!
//! The queries are checked at run time, by the store's tests on a real
//! file, not at compile time.

use std::path::Path;
use std::time::Duration;

use sqlx::sqlite::{SqliteConnectOptions, SqliteJournalMode};
use sqlx::{QueryBuilder, SqlitePool};
use uuid::fmt::Hyphenated;

use super::{Epoch, EventId, Result, Seq, StoreBackend, StoredEvent, failed, fenced, held};
use crate::InstanceId;
use crate::event::Event;

/// Streams and their events in one SQLite file.
pub(super) struct Sqlite(SqlitePool);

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
        Ok(Self(pool))
    }
}

/// One row of `keelrs_events`, as `read` selects it.
#[derive(sqlx::FromRow)]
struct EventRow {
    id: Hyphenated,
    seq: u64,
    dispatch: Option<Hyphenated>,
    #[sqlx(rename = "type")]
    kind: String,
    at: u64,
    event: serde_json::Value,
}

// "Now" in each query: CAST(unixepoch('subsec') * 1000 AS INTEGER), the database's clock in ms.
#[async_trait::async_trait]
impl StoreBackend for Sqlite {
    async fn acquire(&self, agent: &str, instance: &InstanceId, ttl: Duration) -> Result<Epoch> {
        let epoch: u64 = sqlx::query_scalar(
            "INSERT INTO keelrs_streams (agent, instance, epoch, head, expires_at)
             VALUES ($1, $2, 1, 0, CAST(unixepoch('subsec') * 1000 AS INTEGER) + $3)
             ON CONFLICT (agent, instance) DO UPDATE
               SET epoch = keelrs_streams.epoch + 1,
                   expires_at = CAST(unixepoch('subsec') * 1000 AS INTEGER) + $3
               WHERE keelrs_streams.expires_at IS NULL
                  OR keelrs_streams.expires_at <= CAST(unixepoch('subsec') * 1000 AS INTEGER)
             RETURNING epoch",
        )
        .bind(agent)
        .bind(instance.as_str())
        .bind(millis(ttl)?)
        .fetch_optional(&self.0)
        .await
        .map_err(failed)?
        .ok_or_else(|| held(agent, instance))?;
        Ok(Epoch::new(epoch))
    }

    async fn renew(
        &self,
        agent: &str,
        instance: &InstanceId,
        epoch: Epoch,
        ttl: Duration,
    ) -> Result<()> {
        let renewed = sqlx::query(
            "UPDATE keelrs_streams
                SET expires_at = CAST(unixepoch('subsec') * 1000 AS INTEGER) + $4
              WHERE agent = $1 AND instance = $2 AND epoch = $3 AND expires_at IS NOT NULL",
        )
        .bind(agent)
        .bind(instance.as_str())
        .bind(signed(epoch.get())?)
        .bind(millis(ttl)?)
        .execute(&self.0)
        .await
        .map_err(failed)?
        .rows_affected();
        if renewed == 0 {
            return Err(fenced(agent, instance));
        }
        Ok(())
    }

    async fn release(&self, agent: &str, instance: &InstanceId, epoch: Epoch) -> Result<()> {
        sqlx::query(
            "UPDATE keelrs_streams SET expires_at = NULL
              WHERE agent = $1 AND instance = $2 AND epoch = $3",
        )
        .bind(agent)
        .bind(instance.as_str())
        .bind(signed(epoch.get())?)
        .execute(&self.0)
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
        let rows: Vec<EventRow> = sqlx::query_as(
            "SELECT id, seq, dispatch, type, at, event
               FROM keelrs_events
              WHERE agent = $1 AND instance = $2 AND seq > $3
              ORDER BY seq",
        )
        .bind(agent)
        .bind(instance.as_str())
        .bind(signed(after.get())?)
        .fetch_all(&self.0)
        .await
        .map_err(failed)?;
        rows.into_iter()
            .map(|row| {
                let seq = Seq::new(row.seq);
                Ok(StoredEvent {
                    id: EventId(row.id.into_uuid()),
                    agent: agent.to_owned(),
                    instance: instance.clone(),
                    seq,
                    dispatch: row.dispatch.map(|d| d.into_uuid().into()),
                    at: row.at,
                    event: Event::of(seq, row.kind, row.event).map_err(failed)?,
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
        let mut tx = self.0.begin_with("BEGIN IMMEDIATE").await.map_err(failed)?;
        let moved = sqlx::query(
            "UPDATE keelrs_streams SET head = $1
              WHERE agent = $2 AND instance = $3 AND epoch = $4 AND head = $5",
        )
        .bind(signed(events.last().map_or(expected, |e| e.seq).get())?)
        .bind(agent)
        .bind(instance.as_str())
        .bind(signed(epoch.get())?)
        .bind(signed(expected.get())?)
        .execute(&mut *tx)
        .await
        .map_err(failed)?
        .rows_affected();
        if moved == 0 {
            // Dropping `tx` rolls it back.
            return Err(fenced(agent, instance));
        }
        let rows = events
            .iter()
            .map(|e| Ok((e, signed(e.seq.get())?, signed(e.at)?, e.event.to_parts())))
            .collect::<Result<Vec<_>>>()?;
        for chunk in rows.chunks(ROWS_PER_INSERT) {
            QueryBuilder::new(
                "INSERT INTO keelrs_events (agent, instance, seq, id, dispatch, type, at, event) ",
            )
            .push_values(chunk, |mut row, (e, seq, at, (kind, event))| {
                row.push_bind(agent)
                    .push_bind(instance.as_str())
                    .push_bind(*seq)
                    .push_bind(e.id.0.hyphenated())
                    .push_bind(e.dispatch.map(|d| uuid::Uuid::from(d).hyphenated()))
                    .push_bind(kind)
                    .push_bind(*at)
                    .push_bind(event);
            })
            .build()
            .execute(&mut *tx)
            .await
            .map_err(failed)?;
        }
        tx.commit().await.map_err(failed)
    }
}

/// Events per `INSERT`: 8 binds each, under SQLite's 32766 binds per statement.
const ROWS_PER_INSERT: usize = 4000;

/// `n` as SQLite's INTEGER for a bind (sqlx decodes a `u64` but cannot
/// encode one); a value past `i64::MAX` fails the store.
fn signed(n: u64) -> Result<i64> {
    i64::try_from(n).map_err(failed)
}

/// `ttl` in ms, as SQLite's INTEGER.
fn millis(ttl: Duration) -> Result<i64> {
    i64::try_from(ttl.as_millis()).map_err(failed)
}

#[cfg(test)]
mod tests {
    use assert_fs::TempDir;

    use super::super::{Seq, Store};
    use crate::InstanceId;
    use crate::event::{AssistantMessage, Cost, Event, Usage};

    /// A cost that serde_json reads back 1 ulp off without its
    /// `float_roundtrip` feature (`0.1 + 0.2` reads back equal either way).
    const COST: f64 = 0.109_578_605_985_494_63;

    #[tokio::test]
    async fn a_float_cost_reads_back_from_the_file_equal() {
        let dir = TempDir::new().unwrap();
        let store = Store::sqlite(dir.path().join("keel.db")).await.unwrap();
        let id = InstanceId::new("costs");
        let epoch = store.acquire("costs", &id).await.unwrap();
        let answer = AssistantMessage {
            usage: Some(Usage {
                cost: Some(Cost {
                    total: COST,
                    ..Cost::default()
                }),
                ..Usage::default()
            }),
            ..AssistantMessage::default()
        };

        let event = Event::AssistantMessage(answer.clone());
        store
            .append("costs", &id, epoch, Seq::default(), &[(None, event)])
            .await
            .unwrap();
        let stored = store.read("costs", &id, Seq::default()).await.unwrap();

        let [stored] = <[_; 1]>::try_from(stored).unwrap();
        let Event::AssistantMessage(read) = stored.event else {
            panic!("an assistant message");
        };
        assert_eq!(read, answer);
    }
}
