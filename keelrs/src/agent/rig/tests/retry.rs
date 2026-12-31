//! When a run calls its model again after a temporary error, and how long it
//! waits. `ScriptedModel` has no failing turn, and the waits need a paused
//! clock. The errors over HTTP are the `retry` case of
//! `scripts/verify-keelrsd.py`.

use rig_core::test_utils::MockTurn as RigMockTurn;
use tokio::time::Instant;

use super::*;
use crate::agent::SettledValue;

/// The provider's answer with the HTTP status `status` and the text `body`.
fn refusal(status: &str, body: String) -> RigMockTurn {
    RigMockTurn::provider_response_error(status.parse().unwrap(), body, "r1")
}

/// A rate limit that asks for `wait`, such as `1s`.
fn rate_limit(wait: &str) -> RigMockTurn {
    refusal("429", format!("try again in {wait}"))
}

/// Runs a dispatch on a model that answers with `turns`: its result, how many
/// calls the model got, and how long it took.
async fn run(turns: Vec<RigMockTurn>) -> (Result<SettledValue, String>, usize, Duration) {
    let model = RigMockModel::from_turns(turns);
    let mock = model.clone();
    let run = mock_run(
        "mock/model",
        vec![lookup_order()],
        None,
        Arc::new(move |_| Ok(mock.clone().erase())),
    );
    let started = Instant::now();
    let mut stored: Vec<Event> = Vec::new();
    let completed = run.drive(&mut stored).await;
    for event in stored.iter().chain(&completed.events) {
        if let Event::AssistantMessage(answer) = event {
            assert_eq!(answer.elapsed_ms, 0, "a wait counts as the model's time");
        }
    }
    (completed.result, model.request_count(), started.elapsed())
}

#[tokio::test(start_paused = true)]
async fn a_wait_of_five_minutes_is_kept_and_a_longer_one_fails_the_dispatch() {
    let (result, calls, took) = run(vec![rate_limit("5m0s"), RigMockTurn::text("Hi.")]).await;
    assert_eq!(result.expect("the run settled").text, "Hi.");
    assert_eq!(calls, 2);
    assert!(took >= Duration::from_mins(5), "waited {took:?}");

    let (result, calls, took) = run(vec![rate_limit("5m1s"), RigMockTurn::text("Hi.")]).await;
    let reason = result.expect_err("the run settled");
    assert!(reason.contains("try again in 5m1s"), "{reason}");
    assert_eq!((calls, took), (1, Duration::ZERO));
}

#[tokio::test(start_paused = true)]
async fn each_turn_has_its_own_retries() {
    let fails = || vec![rate_limit("1s"); 3];
    let call = RigMockTurn::tool_call("c1", "lookup_order", json!({"order_id": "A1"}));
    let turns = [
        fails(),
        vec![call],
        fails(),
        vec![RigMockTurn::text("Found it.")],
    ];
    let (result, calls, _) = run(turns.concat()).await;
    assert_eq!(result.expect("the run settled").text, "Found it.");
    assert_eq!(calls, 8);
}

#[tokio::test(start_paused = true)]
async fn the_fourth_failure_of_a_call_fails_the_dispatch() {
    let mut turns = vec![rate_limit("1s"); 4];
    turns.push(RigMockTurn::text("Too late."));
    let (result, calls, _) = run(turns).await;
    let reason = result.expect_err("the run settled");
    assert!(reason.contains("429"), "{reason}");
    assert_eq!(calls, 4);
}

#[tokio::test(start_paused = true)]
async fn an_error_that_lasts_fails_the_dispatch_at_once() {
    for status in ["400", "401"] {
        let turns = vec![refusal(status, "no".into()), RigMockTurn::text("Hi.")];
        let (result, calls, took) = run(turns).await;
        let reason = result.expect_err("the run settled");
        assert!(reason.contains(status), "{reason}");
        assert_eq!((calls, took), (1, Duration::ZERO), "{status}");
    }
}
