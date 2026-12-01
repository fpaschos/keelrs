//! How often a run connects its model, counted on a `Connect` of its own:
//! no public seam sees a connection.

use std::sync::atomic::AtomicUsize;

use rig_core::test_utils::{
    MockCompletionModel as RigMockCompletionModel, MockTurn as RigMockTurn,
};

use super::*;

#[tokio::test]
async fn turns_that_declare_the_same_model_connect_it_once() {
    let model = RigMockCompletionModel::from_turns([
        RigMockTurn::tool_call("c1", "lookup_order", json!({"order_id": "A1"})),
        RigMockTurn::text("Found it."),
    ]);
    let connections = Arc::new(AtomicUsize::new(0));
    let (mock, counted) = (model.clone(), connections.clone());
    let run = mock_run(
        vec![lookup_order()],
        None,
        Arc::new(move |_| {
            counted.fetch_add(1, Ordering::SeqCst);
            Ok(mock.clone().erase())
        }),
    );
    let mut stored: Vec<Event> = Vec::new();
    let completed = run.drive(&mut stored).await;
    assert_eq!(completed.result.expect("the run settled").text, "Found it.");
    assert_eq!(model.requests().len(), 2);
    assert_eq!(connections.load(Ordering::SeqCst), 1);
}
