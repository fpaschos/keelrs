//! An instance's actor lives one incarnation: it ends on a lease or store
//! failure. It releases its lease, answers its parked reads with the cause
//! and drops its queued calls. The next call on the same `AgentInstance`
//! starts a new incarnation.

use std::time::Duration;

use keelrs::InstanceId;
use keelrs::store::{Store, StoreError};
use keelrs::testing::ScriptedModel;
use serde_json::json;
use tokio::time::timeout;

use crate::support::{
    Faulty, TIMEOUT, agent, ask, clock, is_fenced, is_unavailable, runtime_on, until_requests,
};

#[tokio::test(start_paused = true)]
async fn a_failed_persist_drops_the_queued_calls_and_a_new_incarnation_runs_the_dispatch_again() {
    let backend = Faulty::default();
    let store = Store::new(backend.clone());
    let agent = agent(|cx| cx.use_tool(clock())).await;
    let model = ScriptedModel::new()
        .calls([("c1", "current_time", json!({}))])
        .reply("One again.")
        .reply("Three.");
    let runtime = runtime_on(&store, &agent, &model);
    let instance = runtime.instance(&agent, InstanceId::fresh()).unwrap();

    // The second append persists the run's first model answer: it waits, then fails.
    backend.hold_append(2);
    let one = instance.dispatch("One").await.unwrap();
    backend.reached().await;
    let two = tokio::spawn({
        let instance = instance.clone();
        async move { instance.dispatch("Two").await }
    });
    // "Two" waits in the inbox, behind the held append.
    tokio::time::sleep(Duration::from_millis(50)).await;
    backend.fail();

    // The failure stops the incarnation, which drops its queued calls.
    let two = timeout(TIMEOUT, two).await.unwrap().unwrap();
    assert!(is_unavailable(&two), "got {two:?}");

    // A new incarnation recovers the stream: "One" never started, so it runs again.
    let reply = ask(&instance, "Three").await;
    assert_eq!(reply.unwrap().text(), "Three.");
    let reply = instance.read(&one).await;
    assert_eq!(reply.unwrap().text(), "One again.");
}

#[tokio::test(start_paused = true)]
async fn a_running_instance_renews_its_lease_past_its_ttl() {
    let store = Store::in_memory();
    let agent = agent(|_| {}).await;
    let model = ScriptedModel::new().hang();
    let runtime = runtime_on(&store, &agent, &model);
    let instance = runtime.instance(&agent, InstanceId::new("live")).unwrap();
    instance.dispatch("One").await.unwrap();
    until_requests(&model, 1).await;
    // Twice the default TTL, in paused time.
    tokio::time::sleep(Duration::from_secs(60)).await;

    let second = runtime_on(&store, &agent, &ScriptedModel::new());
    let other = second.instance(&agent, InstanceId::new("live")).unwrap();
    let held = other.dispatch("Me too").await;
    assert!(
        matches!(held, Err(keelrs::Error::Store(StoreError::Held { .. }))),
        "got {held:?}"
    );
}

#[tokio::test(start_paused = true)]
async fn a_failed_renewal_ends_the_actor_and_releases_its_lease() {
    let backend = Faulty::default();
    let store = Store::new(backend.clone());
    let agent = agent(|_| {}).await;
    let model = ScriptedModel::new().hang();
    let runtime = runtime_on(&store, &agent, &model);
    let instance = runtime
        .instance(&agent, InstanceId::new("renewed"))
        .unwrap();

    let one = instance.dispatch("One").await.unwrap();
    until_requests(&model, 1).await;
    backend.renewals_fail(true);
    // The first renewal is a third of the default 30 s TTL away: wait past it.
    let read = timeout(Duration::from_secs(30), instance.read(&one))
        .await
        .unwrap();
    assert!(is_fenced(&read), "got {read:?}");

    // Released: a second runtime takes the lease at once, without waiting for the TTL.
    backend.renewals_fail(false);
    let model = ScriptedModel::new().reply("One again.");
    let second = runtime_on(&store, &agent, &model);
    let other = second.instance(&agent, InstanceId::new("renewed")).unwrap();
    let reply = timeout(TIMEOUT, other.read(&one)).await.unwrap();
    assert_eq!(reply.unwrap().text(), "One again.");
}

#[tokio::test]
async fn asking_for_an_instance_takes_no_lease() {
    let store = Store::in_memory();
    let agent = agent(|_| {}).await;
    let id = InstanceId::new("lazy");
    let idle = runtime_on(&store, &agent, &ScriptedModel::new());
    let _unused = idle.instance(&agent, id.clone()).unwrap();

    let model = ScriptedModel::new().reply("Hi.");
    let runtime = runtime_on(&store, &agent, &model);
    let instance = runtime.instance(&agent, id).unwrap();
    let reply = ask(&instance, "Hello").await;
    assert_eq!(reply.unwrap().text(), "Hi.");
}

#[tokio::test]
async fn calls_sent_while_the_actor_starts_are_served_in_order() {
    let agent = agent(|_| {}).await;
    let model = ScriptedModel::new().reply("A.").reply("B.").reply("C.");
    let runtime = runtime_on(&Store::in_memory(), &agent, &model);
    let instance = runtime.instance(&agent, InstanceId::fresh()).unwrap();

    let (a, b, c) = tokio::join!(instance.ask("A"), instance.ask("B"), instance.ask("C"));
    let texts = [a, b, c].map(|reply| reply.unwrap().text().to_owned());
    assert_eq!(texts, ["A.", "B.", "C."]);
}

#[tokio::test]
async fn a_held_instance_is_unavailable_once_its_runtime_drops() {
    let agent = agent(|_| {}).await;
    let model = ScriptedModel::new().reply("Hi.");
    let runtime = runtime_on(&Store::in_memory(), &agent, &model);
    let instance = runtime.instance(&agent, InstanceId::new("gone")).unwrap();
    ask(&instance, "Hello").await.unwrap();
    drop(runtime);

    let dispatched = instance.dispatch("Hello").await;
    assert!(is_unavailable(&dispatched), "got {dispatched:?}");
    let aborted = instance.abort().await;
    assert!(is_unavailable(&aborted), "got {aborted:?}");
}

#[tokio::test]
async fn a_call_right_after_a_failed_dispatch_starts_a_new_incarnation() {
    let backend = Faulty::default();
    let store = Store::new(backend.clone());
    let agent = agent(|_| {}).await;
    let model = ScriptedModel::new().reply("Two.");
    let runtime = runtime_on(&store, &agent, &model);
    let instance = runtime.instance(&agent, InstanceId::fresh()).unwrap();

    // The first append stores "One": it fails as soon as it is reached, and
    // the failing command is dropped.
    backend.hold_append(1);
    backend.fail();
    let one = instance.dispatch("One").await;
    assert!(is_unavailable(&one), "got {one:?}");
    let reply = ask(&instance, "Two").await;
    assert_eq!(reply.unwrap().text(), "Two.");
}
