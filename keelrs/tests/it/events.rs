//! An instance's event stream, as a store keeps it: keelrs's own catalog
//! (ADR 0010), one row per fact, in the order the run made them.

use keelrs::InstanceId;
use keelrs::store::Store;
use keelrs::testing::ScriptedModel;
use serde_json::{Value, json};

use crate::support::{Faulty, agent, ask, clock, runtime_on};

#[tokio::test]
async fn a_dispatch_with_one_tool_call_stores_the_catalog_in_order() {
    let backend = Faulty::default();
    let store = Store::new(backend.clone());
    let agent = agent(|cx| cx.use_tool(clock())).await;
    let model = ScriptedModel::new()
        .calls([("c1", "current_time", json!({}))])
        .reply("Noon.");
    let runtime = runtime_on(&store, &agent, &model);
    let instance = runtime.instance(&agent, InstanceId::fresh()).unwrap();

    let reply = ask(&instance, "What time is it?").await.unwrap();
    assert_eq!(reply.text(), "Noon.");

    let origin = json!({"api": "mock.script", "provider": "mock", "model": "mock-model"});
    let rows: Vec<Value> = backend
        .events()
        .into_iter()
        .map(|stored| json!({"type": stored.kind, "event": masked(stored.event)}))
        .collect();
    assert_eq!(
        rows,
        [
            json!({"type": "created", "event": {"data": null}}),
            json!({"type": "dispatched", "event": {"text": "What time is it?"}}),
            json!({"type": "user_message", "event": {
                "content": [{"type": "text", "text": "What time is it?"}]}}),
            json!({"type": "assistant_message", "event": {
                "content": [{"type": "tool_call", "id": "c1", "name": "current_time", "arguments": {}}],
                "origin": origin,
                "stop": "tool_use",
                "elapsed_ms": "<ms>"}}),
            json!({"type": "tool_result", "event": {
                "call": "c1",
                "name": "current_time",
                "content": [{"type": "text", "text": "noon"}],
                "elapsed_ms": "<ms>"}}),
            json!({"type": "tool_results_committed", "event": {}}),
            json!({"type": "assistant_message", "event": {
                "content": [{"type": "text", "text": "Noon."}],
                "origin": origin,
                "stop": "stop",
                "elapsed_ms": "<ms>"}}),
            json!({"type": "settled", "event": {"outcome": "replied", "text": "Noon."}}),
        ]
    );
}

/// `event` with its time in ms masked: it changes from run to run.
fn masked(mut event: Value) -> Value {
    if let Some(ms) = event.get_mut("elapsed_ms") {
        assert!(ms.is_u64(), "elapsed_ms is a whole number of ms, got {ms}");
        *ms = json!("<ms>");
    }
    event
}
