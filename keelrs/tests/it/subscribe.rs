//! An instance's event bus: a [`Subscription`] yields the instance's stored
//! events, first the recorded ones and then each new one as it commits.
//! Time is paused: the tests wait on events, never on sleeps.

use futures::{Stream, StreamExt};
use keelrs::event::Event;
use keelrs::store::{Seq, Store, StoredEvent};
use keelrs::testing::ScriptedModel;
use keelrs::{Error, InstanceId, Offset, Subscription};
use serde_json::json;
use tokio::time::timeout;

use crate::support::{TIMEOUT, agent, ask, clock, instance, is_held, runtime_on, until_requests};

/// Reads `events` up to and with the first event that is `last`.
async fn until(events: &mut Subscription, last: fn(&Event) -> bool) -> Vec<StoredEvent> {
    let mut seen = Vec::new();
    timeout(TIMEOUT, async {
        while let Some(e) = events.next().await {
            let e = e.expect("the subscription catches up");
            let done = last(&e.event);
            seen.push(e);
            if done {
                return;
            }
        }
        panic!("the subscription ended before the event it waits for");
    })
    .await
    .expect("the event commits");
    seen
}

fn settled(e: &Event) -> bool {
    matches!(e, Event::Settled(_))
}

fn committed(e: &Event) -> bool {
    matches!(e, Event::ToolResultsCommitted { .. })
}

fn seqs(events: &[StoredEvent]) -> Vec<u64> {
    events.iter().map(|e| e.seq.get()).collect()
}

#[tokio::test(start_paused = true)]
async fn earliest_mid_dispatch_gets_every_event_once() {
    let agent = agent(|cx| cx.use_tool(clock())).await;
    let model = ScriptedModel::new()
        .calls([("c1", "current_time", json!({}))])
        .hang();
    let (_runtime, instance) = instance(&agent, &model);
    instance.dispatch("What time is it?").await.unwrap();

    let mut events = instance.subscribe(Offset::Earliest).await.unwrap();
    let mut seen = until(&mut events, committed).await;
    instance.abort().await.unwrap();
    seen.extend(until(&mut events, settled).await);

    assert_eq!(seqs(&seen), (1..=seen.len() as u64).collect::<Vec<_>>());
    let events: Vec<&Event> = seen.iter().map(|e| &e.event).collect();
    assert!(
        matches!(
            events[..],
            [
                Event::Created { .. },
                Event::Dispatched { .. },
                Event::UserMessage { .. },
                Event::AssistantMessage(_),
                Event::ToolResult(_),
                Event::ToolResultsCommitted { .. },
                Event::Settled(_),
            ]
        ),
        "got {events:?}"
    );
}

#[tokio::test(start_paused = true)]
async fn a_replay_equals_what_was_seen_live() {
    let agent = agent(|cx| cx.use_tool(clock())).await;
    let model = ScriptedModel::new()
        .calls([("c1", "current_time", json!({}))])
        .hang();
    let (_runtime, instance) = instance(&agent, &model);
    let mut live = instance.subscribe(Offset::Earliest).await.unwrap();
    instance.dispatch("What time is it?").await.unwrap();
    let mut seen = until(&mut live, committed).await;
    instance.abort().await.unwrap();
    seen.extend(until(&mut live, settled).await);

    let mut replay = instance.subscribe(Offset::Earliest).await.unwrap();
    assert_eq!(until(&mut replay, settled).await, seen);
}

#[tokio::test(start_paused = true)]
async fn latest_gets_only_events_after_the_subscribe() {
    let agent = agent(|_| {}).await;
    let model = ScriptedModel::new().reply("A.").reply("B.");
    let (_runtime, instance) = instance(&agent, &model);
    ask(&instance, "A").await.unwrap();

    let mut events = instance.subscribe(Offset::Latest).await.unwrap();
    let second = ask(&instance, "B").await.unwrap();
    let seen = until(&mut events, settled).await;

    assert!(matches!(seen[0].event, Event::Dispatched { .. }));
    assert!(
        seen.iter()
            .all(|e| e.dispatch == Some(second.dispatch_id()))
    );
}

#[tokio::test(start_paused = true)]
async fn after_resumes_at_the_next_seq() {
    let agent = agent(|_| {}).await;
    let model = ScriptedModel::new().reply("A.");
    let (_runtime, instance) = instance(&agent, &model);
    ask(&instance, "A").await.unwrap();

    // `created` and `dispatched` were stored together: this starts inside their chunk.
    let mut events = instance
        .subscribe(Offset::After(Seq::new(1)))
        .await
        .unwrap();
    let seen = until(&mut events, settled).await;
    assert_eq!(seqs(&seen), (2..=seen.len() as u64 + 1).collect::<Vec<_>>());
    assert!(matches!(seen[0].event, Event::Dispatched { .. }));
}

#[tokio::test(start_paused = true)]
async fn a_receipt_offset_starts_at_its_dispatched_event() {
    let agent = agent(|_| {}).await;
    let model = ScriptedModel::new().reply("A.").reply("B.");
    let (_runtime, instance) = instance(&agent, &model);
    ask(&instance, "A").await.unwrap();
    let receipt = instance.dispatch("B").await.unwrap();

    let mut events = instance.subscribe(receipt.offset()).await.unwrap();
    let first = timeout(TIMEOUT, events.next())
        .await
        .expect("the first event commits")
        .expect("the subscription has an event")
        .expect("the subscription catches up");

    assert!(
        matches!(&first.event, Event::Dispatched { text, .. } if text == "B"),
        "got {first:?}"
    );
    assert_eq!(first.dispatch, Some(receipt.dispatch_id()));
}

#[tokio::test(start_paused = true)]
async fn many_subscriptions_see_the_same_events() {
    let agent = agent(|_| {}).await;
    let model = ScriptedModel::new().reply("A.");
    let (_runtime, instance) = instance(&agent, &model);
    let mut one = instance.subscribe(Offset::Earliest).await.unwrap();
    let mut two = instance.subscribe(Offset::Latest).await.unwrap();
    ask(&instance, "A").await.unwrap();

    let seen = until(&mut one, settled).await;
    assert_eq!(until(&mut two, settled).await, seen);
    assert_eq!(seqs(&seen), (1..=seen.len() as u64).collect::<Vec<_>>());
}

#[tokio::test(start_paused = true)]
async fn a_slow_subscription_recovers_without_a_gap() {
    let agent = agent(|cx| cx.use_tool(clock())).await.max_turns(400);
    let mut model = ScriptedModel::new();
    for i in 0..300 {
        model = model.calls([(&*format!("c{i}"), "current_time", json!({}))]);
    }
    let model = model.reply("Done.");
    let (_runtime, instance) = instance(&agent, &model);
    let mut events = instance.subscribe(Offset::Earliest).await.unwrap();

    // Over 256 commits, none read until the dispatch settled.
    ask(&instance, "Count to 300.").await.unwrap();
    let seen = until(&mut events, settled).await;

    assert!(seen.len() > 600, "got {} events", seen.len());
    assert_eq!(seqs(&seen), (1..=seen.len() as u64).collect::<Vec<_>>());
}

#[tokio::test(start_paused = true)]
async fn a_subscription_that_cannot_catch_up_ends_with_the_error() {
    let agent = agent(|cx| cx.use_tool(clock())).await.max_turns(400);
    let mut model = ScriptedModel::new();
    for i in 0..300 {
        model = model.calls([(&*format!("c{i}"), "current_time", json!({}))]);
    }
    let model = model.reply("Done.");
    let (runtime, instance) = instance(&agent, &model);
    let mut events = instance.subscribe(Offset::Earliest).await.unwrap();

    // Over 256 commits, none read; then no runtime is left to catch up from.
    ask(&instance, "Count to 300.").await.unwrap();
    drop(runtime);

    let next = timeout(TIMEOUT, events.next()).await.expect("an item");
    assert!(
        matches!(next, Some(Err(Error::InstanceUnavailable { .. }))),
        "got {next:?}"
    );
    let next = timeout(TIMEOUT, events.next()).await.expect("the end");
    assert!(next.is_none(), "got {next:?}");
}

#[tokio::test(start_paused = true)]
async fn a_subscription_ends_when_its_runtime_drops() {
    let agent = agent(|_| {}).await;
    let model = ScriptedModel::new().reply("A.");
    let (runtime, instance) = instance(&agent, &model);
    let mut events = instance.subscribe(Offset::Earliest).await.unwrap();
    ask(&instance, "A").await.unwrap();
    until(&mut events, settled).await;
    drop(runtime);

    let next = timeout(TIMEOUT, events.next())
        .await
        .expect("the subscription ends");
    assert!(next.is_none(), "got {next:?}");
}

#[tokio::test(start_paused = true)]
async fn subscribing_where_the_lease_is_held_fails() {
    let store = Store::in_memory();
    let agent = agent(|_| {}).await;
    let model = ScriptedModel::new().hang();
    let first = runtime_on(&store, &agent, &model);
    let holder = first.instance(&agent, InstanceId::new("held")).unwrap();
    holder.dispatch("One").await.unwrap();
    until_requests(&model, 1).await;

    let second = runtime_on(&store, &agent, &ScriptedModel::new());
    let other = second.instance(&agent, InstanceId::new("held")).unwrap();
    let subscribed = other.subscribe(Offset::Earliest).await;
    assert!(is_held(&subscribed), "got {subscribed:?}");
}

#[test]
fn a_subscription_is_send_unpin_and_static() {
    fn check<S: Stream<Item = keelrs::Result<StoredEvent>> + Send + Unpin + 'static>() {}
    check::<Subscription>();
}
