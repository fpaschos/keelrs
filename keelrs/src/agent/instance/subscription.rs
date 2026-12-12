//! An instance's event bus: [`AgentInstance::subscribe`] and the
//! [`Subscription`] it returns. The actor keeps the stream's events and sends
//! each committed chunk on a broadcast channel; a subscription takes its
//! catch-up and its receiver from the actor in one command, so no event falls
//! between them.

use std::collections::VecDeque;
use std::fmt;
use std::pin::Pin;
use std::sync::Arc;
use std::task::{Context, Poll};

use futures::stream::{BoxStream, Stream, StreamExt};
use tokio::sync::broadcast::{self, error::RecvError};

use super::AgentInstance;
use crate::Result;
use crate::store::{Seq, StoredEvent};

/// The committed chunks a subscriber may fall behind by before it catches up
/// from the actor.
pub(super) const LIVE_CAPACITY: usize = 256;

/// Where a subscription starts in an instance's event stream: a position counted in `seq`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Offset {
    /// Every recorded event, then each new one.
    Earliest,
    /// Only the events recorded after the call to `subscribe`.
    Latest,
    /// The events with a higher `seq` than this one, then each new one.
    After(Seq),
}

impl Offset {
    /// The `seq` this offset starts after, given the stream's `head`.
    pub(super) fn after(self, head: Seq) -> Seq {
        match self {
            Self::Earliest => Seq::default(),
            Self::Latest => head,
            Self::After(seq) => seq,
        }
    }
}

/// What the actor answers a subscribe with, at once: the recorded chunks
/// from the offset, a receiver of every later chunk, and the `seq` the
/// subscription starts after.
pub(super) struct Subscribed {
    pub(super) past: Vec<Arc<[StoredEvent]>>,
    pub(super) live: broadcast::Receiver<Arc<[StoredEvent]>>,
    pub(super) after: Seq,
}

/// A subscription to one agent instance's event stream. Ends (`None`) when the
/// instance's incarnation ends. Never blocks the instance: a subscription that falls
/// behind catches up by itself. When it cannot catch up, it gives out that error as
/// its last item, then ends.
///
/// The [`futures`] [`Stream`] is the one way to consume it: a subscription has no
/// method of its own for that. Consume it with [`StreamExt`](futures::StreamExt) or
/// [`TryStreamExt`](futures::TryStreamExt), and build every consumer as an adapter on
/// a `Stream<Item = Result<StoredEvent>>`, as [`TraceExt`](crate::trace::TraceExt)
/// is, not on `Subscription` itself: the same consumer then takes a filtered or a
/// merged stream, or a test's `stream::iter`.
///
/// ```
/// use futures::{Stream, StreamExt};
/// use keelrs::store::StoredEvent;
///
/// async fn follow(events: impl Stream<Item = keelrs::Result<StoredEvent>>) {
///     let mut events = std::pin::pin!(events);
///     while let Some(e) = events.next().await {
///         match e {
///             Ok(e) => println!("{}", e.seq.get()),
///             Err(error) => eprintln!("stopped: {error}"),
///         }
///     }
/// }
/// ```
pub struct Subscription {
    inner: BoxStream<'static, Result<StoredEvent>>,
}

impl Subscription {
    /// Gives out the events of `subscribed` after its start, then the live ones.
    pub(super) fn new(instance: AgentInstance, subscribed: Subscribed) -> Self {
        let state = State::new(instance, subscribed);
        Self {
            inner: futures::stream::unfold(Some(state), |s| async move { next_event(s?).await })
                .boxed(),
        }
    }
}

/// The one way to consume a subscription (see [`Subscription`]).
impl Stream for Subscription {
    type Item = Result<StoredEvent>;

    fn poll_next(
        mut self: Pin<&mut Self>,
        cx: &mut Context<'_>,
    ) -> Poll<Option<Result<StoredEvent>>> {
        self.inner.poll_next_unpin(cx)
    }
}

impl fmt::Debug for Subscription {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Subscription").finish_non_exhaustive()
    }
}

/// Where a subscription is: the chunks it has yet to give out, and the receiver of the next.
struct State {
    /// To subscribe again after falling behind.
    instance: AgentInstance,
    chunks: VecDeque<Arc<[StoredEvent]>>,
    /// The index of the next event in the first chunk.
    next_index: usize,
    live: broadcast::Receiver<Arc<[StoredEvent]>>,
    /// The `seq` of the last event given out, or where the subscription started.
    last: Seq,
}

impl State {
    /// Reads `subscribed`: its chunks after its start, then its receiver.
    fn new(instance: AgentInstance, subscribed: Subscribed) -> Self {
        let Subscribed { past, live, after } = subscribed;
        Self {
            instance,
            chunks: past.into(),
            next_index: 0,
            live,
            last: after,
        }
    }
}

/// Gives out the next event after `s.last`, or the error of a failed catch-up with no
/// state after it; `None` once the incarnation ended.
async fn next_event(mut s: State) -> Option<(Result<StoredEvent>, Option<State>)> {
    loop {
        if let Some(chunk) = s.chunks.front() {
            if let Some(e) = chunk.get(s.next_index) {
                s.next_index += 1;
                // The one cut at the offset: skips the start of the first
                // recorded chunk, and, for `After(n)` past the head, the
                // first live ones.
                if e.seq > s.last {
                    s.last = e.seq;
                    return Some((Ok(e.clone()), Some(s)));
                }
                continue;
            }
            s.chunks.pop_front();
            s.next_index = 0;
            continue;
        }
        match s.live.recv().await {
            Ok(chunk) => s.chunks.push_back(chunk),
            // Fell behind: catch up from the actor. Should the actor have
            // stopped meanwhile, this starts a new incarnation (a known race).
            Err(RecvError::Lagged(_)) => {
                match s.instance.ask_subscribe(Offset::After(s.last)).await {
                    Ok(again) => s = State::new(s.instance, again),
                    Err(e) => return Some((Err(e), None)),
                }
            }
            Err(RecvError::Closed) => return None,
        }
    }
}

/// The chunks of `chunks` that hold an event with a higher `seq` than `after`;
/// the first may also hold earlier ones, which [`next_event`] skips.
pub(super) fn chunks_after(chunks: &[Arc<[StoredEvent]>], after: Seq) -> Vec<Arc<[StoredEvent]>> {
    let first = chunks.partition_point(|c| c.last().is_some_and(|e| e.seq <= after));
    chunks[first..].to_vec()
}
