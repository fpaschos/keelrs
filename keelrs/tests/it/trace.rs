//! Logs through the bus: [`TraceExt::trace`] logs a subscription's events,
//! one `invoke_agent` span for each dispatch, under the application's
//! subscriber; here a `fmt` subscriber that writes to a buffer.

use std::io;
use std::sync::{Arc, Mutex};

use futures::stream;
use keelrs::store::StoredEvent;
use keelrs::trace::TraceExt;
use keelrs::{Error, InstanceId};
use serde_json::{Value, json};
use tokio::time::timeout;
use tracing_subscriber::fmt::MakeWriter;

use crate::support::TIMEOUT;

const DISPATCH: &str = "01940000-0000-7000-8000-00000000000d";

/// What a `fmt` subscriber writes; shared with the test that reads it.
#[derive(Clone, Default)]
struct Buffer(Arc<Mutex<Vec<u8>>>);

impl io::Write for Buffer {
    fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
        self.0.lock().unwrap().extend_from_slice(bytes);
        Ok(bytes.len())
    }

    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

impl MakeWriter<'_> for Buffer {
    type Writer = Self;

    fn make_writer(&self) -> Self {
        self.clone()
    }
}

/// The event `event` of type `kind` at `seq`, made `at` ms, in dispatch `DISPATCH`.
fn stored(seq: u64, at: u64, kind: &str, event: Value) -> keelrs::Result<StoredEvent> {
    let mut row = json!({
        "id": format!("01940000-0000-7000-8000-{seq:012}"),
        "agent": "reviewer",
        "instance": "pr-7",
        "seq": seq,
        "dispatch": DISPATCH,
        "at": at,
        "type": kind,
    });
    row["event"] = event;
    Ok(serde_json::from_value(row).unwrap())
}

/// One dispatch: a tool call, its result, then a reply.
fn replied_run() -> Vec<keelrs::Result<StoredEvent>> {
    let origin = json!({"api": "mock.script", "provider": "mock", "model": "mock-model"});
    vec![
        stored(2, 1_000, "dispatched", json!({"text": "Review it."})),
        stored(3, 1_001, "user_message", json!({"content": []})),
        stored(
            4,
            1_008,
            "assistant_message",
            json!({
            "content": [{"type": "tool_call", "id": "c1", "name": "current_time", "arguments": {}}],
            "origin": origin,
            "usage": {"input": 10, "output": 5, "cost": {"total": 0.01}},
            "elapsed_ms": 7}),
        ),
        stored(
            5,
            1_011,
            "tool_result",
            json!({
            "call": "c1", "name": "current_time", "content": [], "elapsed_ms": 3}),
        ),
        stored(6, 1_011, "tool_results_committed", json!({})),
        stored(
            7,
            1_250,
            "settled",
            json!({"outcome": "replied", "text": "Fine."}),
        ),
    ]
}

/// One dispatch whose tool timed out, then failed.
fn failed_run() -> Vec<keelrs::Result<StoredEvent>> {
    vec![
        stored(2, 1_000, "dispatched", json!({"text": "Review it."})),
        stored(
            3,
            1_020,
            "tool_result",
            json!({
            "call": "c1", "name": "bash", "content": [], "is_error": true,
            "failure": "timeout", "elapsed_ms": 20}),
        ),
        stored(
            4,
            1_030,
            "settled",
            json!({"outcome": "failed", "reason": "boom"}),
        ),
    ]
}

/// What `trace` logs for `items`, one line each.
async fn logs(
    items: impl futures::Stream<Item = keelrs::Result<StoredEvent>> + Send + 'static,
) -> Vec<String> {
    let buffer = Buffer::default();
    let subscriber = tracing_subscriber::fmt()
        .with_writer(buffer.clone())
        .with_ansi(false)
        .without_time()
        .finish();
    let _default = tracing::subscriber::set_default(subscriber);
    timeout(TIMEOUT, items.trace())
        .await
        .expect("the logging ends");
    let text = String::from_utf8(buffer.0.lock().unwrap().clone()).unwrap();
    text.lines().map(str::to_owned).collect()
}

#[tokio::test]
async fn trace_logs_a_dispatch_as_one_span() {
    let lines = logs(stream::iter(replied_run())).await;

    let span = format!("invoke_agent{{agent=reviewer instance=pr-7 dispatch={DISPATCH}}}");
    let expected = [
        "model answered model=mock-model input_tokens=10 output_tokens=5 cost=0.01 elapsed_ms=7",
        "tool returned tool=current_time is_error=false elapsed_ms=3",
        "settled outcome=\"replied\" elapsed_ms=250",
    ];
    assert_eq!(lines.len(), expected.len(), "got {lines:#?}");
    for (line, message) in lines.iter().zip(expected) {
        assert!(line.starts_with(" INFO "), "got {line}");
        assert!(line.contains(&span), "got {line}");
        assert!(line.ends_with(message), "got {line}, not {message}");
    }
}

#[tokio::test]
async fn trace_writes_failure_fields_only_on_failure() {
    // A run with no failure has neither field: `trace_logs_a_dispatch_as_one_span`
    // checks its whole lines.
    let failed = logs(stream::iter(failed_run())).await;

    assert_eq!(failed.len(), 2, "got {failed:#?}");
    assert!(
        failed[0].ends_with("tool returned tool=bash is_error=true failure=Timeout elapsed_ms=20"),
        "got {}",
        failed[0]
    );
    assert!(failed[1].starts_with(" WARN "), "got {}", failed[1]);
    assert!(
        failed[1].ends_with("settled outcome=\"failed\" reason=boom elapsed_ms=30"),
        "got {}",
        failed[1]
    );
}

#[tokio::test]
async fn trace_logs_an_error_item_and_goes_on() {
    // A merged stream: one subscription's error, then another's events.
    let mut items = replied_run();
    let unavailable = Error::InstanceUnavailable {
        agent: "planner".to_owned(),
        id: InstanceId::new("plan-1"),
    };
    items.insert(1, Err(unavailable));
    let lines = logs(stream::iter(items)).await;

    assert_eq!(lines.len(), 4, "got {lines:#?}");
    assert!(lines[0].starts_with("ERROR "), "got {}", lines[0]);
    assert!(
        lines[0].contains("stopped following an instance"),
        "got {}",
        lines[0]
    );
    assert!(
        lines[3].ends_with("settled outcome=\"replied\" elapsed_ms=250"),
        "got {}",
        lines[3]
    );
}
