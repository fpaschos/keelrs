//! What an instance's event stream adds up to: [`Folded`], built by
//! [`Folded::apply`] alike when recovering the stream and after each append.

use std::collections::{HashMap, VecDeque};

use serde_json::Value;

use super::SettledValue;
use crate::agent::rig::{self, Message};
use crate::builtin::structured::StructuredSpec;
use crate::event::Event;
use crate::store::{self, Seq, StoreError};
use crate::{DispatchId, Outcome};

/// A dispatch stored and not yet settled.
#[derive(Debug, Clone)]
pub(super) struct Admitted {
    pub(super) dispatch: DispatchId,
    pub(super) text: String,
    pub(super) structured: Option<StructuredSpec>,
    /// Whether its run has stored anything yet.
    pub(super) started: bool,
}

/// What the instance's event stream adds up to; changed only by `apply`.
#[derive(Debug, Default)]
pub(super) struct Folded {
    /// The `seq` of the last event.
    pub(super) last: Seq,
    /// The data the instance was created with.
    pub(super) data: Option<Value>,
    /// Every message of every dispatch, as the next run's history: a cache of
    /// the events in Rig's form (ADR 0004, rule 4), kept so a dispatch does not
    /// convert the whole event stream again. It trades memory for CPU: the actor
    /// also keeps the events themselves (`InstanceActor::events`), so this can be
    /// dropped and built from them at each dispatch, with no change outside the actor.
    pub(super) history: Vec<Message>,
    pub(super) settled: HashMap<DispatchId, Result<SettledValue, Outcome>>,
    /// Stored dispatches not yet settled, in order; the first may be running.
    pub(super) pending: VecDeque<Admitted>,
}

impl Folded {
    /// Folds `event`; fails on a stored message Rig refuses, which the
    /// history cannot hold.
    pub(super) fn apply(
        &mut self,
        seq: Seq,
        dispatch: Option<DispatchId>,
        event: Event,
    ) -> Result<(), StoreError> {
        self.last = seq;
        // Idempotent: the front dispatch's first message or tool result sets
        // `started`; every later one sets it again, which changes nothing.
        if !matches!(
            event,
            Event::Created { .. } | Event::Dispatched { .. } | Event::Settled(_)
        ) && let Some(first) = self.pending.front_mut()
            && Some(first.dispatch) == dispatch
        {
            first.started = true;
        }
        match event {
            Event::Created { data } => self.data = Some(data),
            Event::Dispatched { text, structured } => {
                if let Some(dispatch) = dispatch {
                    self.pending.push_back(Admitted {
                        dispatch,
                        text,
                        structured,
                        started: false,
                    });
                }
            }
            Event::Settled(settled) => {
                if let Some(dispatch) = dispatch {
                    self.pending.retain(|a| a.dispatch != dispatch);
                    self.settled.insert(dispatch, settled.into());
                }
            }
            // A message or tool result: the history the next run reads.
            event => {
                rig::record(&mut self.history, &event)
                    .map_err(|e| store::failed(format_args!("event {seq}: {e}")))?;
            }
        }
        Ok(())
    }
}
