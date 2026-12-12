//! Traces an instance's events with [`tracing`]: an adapter on a
//! [`Subscription`](crate::Subscription) (ADR 0011).
//!
//! keelrs installs no subscriber: the application chooses where the lines go.
//! Each dispatch is one `invoke_agent` span, from its `dispatched` event to
//! its `settled` one; its model answers and tool results are lines in it.
//! The lines hold ids, counts and durations, never message text, a reply,
//! reasoning, tool arguments or tool results.

use futures::future::BoxFuture;
use futures::{FutureExt, Stream, StreamExt};
use tracing::{Span, error, field, info, info_span, warn};

use crate::Result;
use crate::event::{Event, Settled};
use crate::store::StoredEvent;

/// Logs a stream of stored events, such as a [`Subscription`](crate::Subscription).
pub trait TraceExt: Stream<Item = Result<StoredEvent>> + Send + Sized + 'static {
    /// Logs each event until the stream ends; an `Err` item is logged at
    /// `error`, and the logging goes on with the stream's other items, such as
    /// another instance's in a merged stream. Spawn it, or await it.
    fn trace(self) -> BoxFuture<'static, ()> {
        run(self).boxed()
    }
}

impl<S: Stream<Item = Result<StoredEvent>> + Send + 'static> TraceExt for S {}

/// Logs `events`, keeping the running dispatch's span open between them.
async fn run(events: impl Stream<Item = Result<StoredEvent>>) {
    let mut events = std::pin::pin!(events);
    // The running dispatch's span, and its `dispatched` event's time.
    let mut open: Option<(Span, u64)> = None;
    while let Some(item) = events.next().await {
        let e = match item {
            Ok(e) => e,
            // That subscription's last item; in a merged stream, the others go on.
            Err(error) => {
                error!(%error, "stopped following an instance");
                continue;
            }
        };
        match &e.event {
            Event::Dispatched { .. } => {
                let span = info_span!(
                    parent: None,
                    "invoke_agent",
                    agent = %e.agent,
                    instance = %e.instance,
                    dispatch = e.dispatch.map(field::display),
                );
                open = Some((span, e.at));
            }
            Event::AssistantMessage(m) => {
                let Some((span, _)) = &open else { continue };
                let usage = m.usage.as_ref();
                info!(
                    parent: span,
                    model = m.origin.as_ref().map(|o| field::display(&o.model)),
                    input_tokens = usage.and_then(|u| u.input),
                    output_tokens = usage.and_then(|u| u.output),
                    cost = usage.and_then(|u| u.cost.as_ref()).map(|c| c.total),
                    elapsed_ms = m.elapsed_ms,
                    "model answered"
                );
            }
            Event::ToolResult(r) => {
                let Some((span, _)) = &open else { continue };
                info!(
                    parent: span,
                    tool = %r.name,
                    is_error = r.is_error,
                    failure = r.failure.as_ref().map(field::debug),
                    elapsed_ms = r.elapsed_ms,
                    "tool returned"
                );
            }
            Event::Settled(settled) => {
                let Some((span, started)) = open.take() else {
                    continue;
                };
                let elapsed_ms = e.at.saturating_sub(started);
                match settled {
                    Settled::Replied { .. } => {
                        info!(parent: &span, outcome = "replied", elapsed_ms, "settled");
                    }
                    Settled::Failed { reason } => {
                        warn!(parent: &span, outcome = "failed", %reason, elapsed_ms, "settled");
                    }
                    Settled::Aborted => {
                        warn!(parent: &span, outcome = "aborted", elapsed_ms, "settled");
                    }
                }
            }
            Event::Created { .. } | Event::UserMessage { .. } | Event::ToolResultsCommitted {} => {}
        }
    }
}
