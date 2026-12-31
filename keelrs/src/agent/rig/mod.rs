//! The Rig integration: steps one Rig `AgentRun` per dispatch. With `builtin`
//! and `sandbox::local`, one of the private modules where Rig types appear
//! (ADR 0004 rule 2).
//!
//! Each turn's tools go to the model and stay pinned for the `CallTools`
//! step that follows its model call (How a tool call runs).
//!
//! `convert/` converts between Rig's types and keelrs's, both ways; `history.rs`
//! holds the messages a run accepted; `run.rs` the run;
//! `call.rs` how one tool call runs; `thinking.rs` the thinking level a model
//! gets; `scripted.rs` the scripted model behind `keelrs::testing`.

mod call;
mod convert;
mod history;
mod run;
#[cfg(feature = "testing")]
mod scripted;
mod thinking;

pub(crate) use call::args_schema;
#[cfg(test)]
pub(crate) use call::call;
pub(crate) use history::{Message, close_pending, record};
pub(crate) use run::{Connect, PersistSink, Run, RunCompleted, connect_catalog};
#[cfg(feature = "testing")]
pub(crate) use scripted::Script;

#[cfg(test)]
pub(crate) mod tests;
