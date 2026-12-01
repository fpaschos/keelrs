//! One call through the crate-private `rig::call`, the seam `answer` runs it with:
//! arguments, decode errors and timeouts no public seam reaches alone. And
//! `answer`'s kept result against the one Rig commits, which no public seam sees.

use std::collections::{BTreeSet, HashMap};

use rig_agent::run::{
    AgentRun as RigAgentRun, AgentRunStep as RigAgentRunStep, ModelTurn as RigModelTurn,
    PendingToolCall as RigPendingToolCall, TurnPolicy as RigTurnPolicy,
};
use rig_core::completion::{
    AssistantContent as RigAssistantContent, AssistantMessage as RigAssistantMessage,
    Usage as RigUsage,
};
use rig_core::message::{
    CallId as RigCallId, Message as RigMessage, ToolCall as RigToolCall,
    ToolFunction as RigToolFunction, ToolName as RigToolName, UserContent as RigUserContent,
};
use rig_core::tool::ToolErrorKind as RigToolErrorKind;

use super::super::call::answer;
use super::super::convert::{ToRig as _, tool_result_to_rig};
use super::*;
use crate::tool::Called;

/// A run whose model made the one `call`, and that call as the run hands it over.
fn pending(call: RigToolCall) -> (RigAgentRun, RigPendingToolCall) {
    let mut run = RigAgentRun::new("Go").max_turns(2);
    assert!(matches!(
        run.next_step(),
        Ok(RigAgentRunStep::CallModel { .. })
    ));
    let tools = BTreeSet::from([call.function.name.to_string()]);
    let policy = RigTurnPolicy::new(tools, None, None).unwrap();
    let turn = RigModelTurn::new(
        RigAssistantMessage::default(),
        vec![RigAssistantContent::ToolCall(call)],
        RigUsage::default(),
        policy,
        json!({}),
    );
    run.model_response(turn).unwrap();
    let Ok(RigAgentRunStep::CallTools { mut calls }) = run.next_step() else {
        panic!("the run calls tools");
    };
    (run, calls.pop().unwrap())
}

#[tokio::test]
async fn a_malformed_calls_part_is_the_result_rig_commits() {
    let name = RigToolName::new("lookup_order").unwrap();
    let (mut run, call) = pending(RigToolCall::from_wire(
        "c1",
        RigToolFunction::parse(name, "{\"order_id\":"),
    ));
    let (answer, part) = answer(call, &HashMap::new(), &unused()).await.unwrap();
    run.answer(answer).unwrap();
    let RigMessage::User { content } = run.messages().last().unwrap().as_ref() else {
        panic!("the run committed a user message");
    };
    let committed: Vec<_> = content.iter().collect();
    let kept = tool_result_to_rig(&part, RigCallId::from_wire("c1")).unwrap();
    assert_eq!(committed, [&RigUserContent::ToolResult(kept)]);
}

#[tokio::test]
async fn a_call_gets_its_arguments_and_id_and_settles_to_its_value() {
    let called = call(
        &lookup_order(),
        json!({"order_id": "A1"}),
        "c1".into(),
        &unused(),
    )
    .await;
    assert_eq!(called, Ok(json!({"order": "A1", "call": "c1"})));
}

#[tokio::test]
async fn an_app_error_fails_the_call_as_other_with_its_message() {
    let tool = Tool::host(
        "lookup_order",
        "Look up an order.",
        async |call: ToolCall<Order>| Err::<(), _>(format!("no order {}", call.data.order_id)),
    );
    let called = call(&tool, json!({"order_id": "Z9"}), "c1".into(), &unused()).await;
    assert_eq!(called, Err(Failed::new(FailKind::Other, "no order Z9")));
}

#[tokio::test]
async fn arguments_that_break_the_schema_are_invalid_args_and_the_tool_does_not_run() {
    let ran = Arc::new(AtomicBool::new(false));
    let tool = Tool::host("lookup_order", "Look up an order.", {
        let ran = ran.clone();
        async move |_: ToolCall<Order>| {
            ran.store(true, Ordering::SeqCst);
            Ok::<_, Infallible>("found")
        }
    });
    let failed = call(&tool, json!({"order_id": 5}), "c1".into(), &unused())
        .await
        .unwrap_err();
    assert!(!ran.load(Ordering::SeqCst));
    assert_eq!(failed.kind, FailKind::InvalidArgs);
    assert!(failed.message.contains("do not fit its schema"), "{failed}");
}

#[derive(Deserialize, JsonSchema)]
struct Ping {
    /// The schema takes any string; only an IPv4 address decodes.
    #[schemars(with = "String")]
    host: std::net::Ipv4Addr,
}

#[tokio::test]
async fn arguments_the_schema_takes_but_that_do_not_decode_are_invalid_args() {
    let tool = Tool::host("ping", "Ping a host.", async |call: ToolCall<Ping>| {
        Ok::<_, Infallible>(call.data.host.to_string())
    });
    let failed = call(&tool, json!({"host": "nowhere"}), "c1".into(), &unused())
        .await
        .unwrap_err();
    assert_eq!(failed.kind, FailKind::InvalidArgs);
    assert!(
        failed
            .message
            .starts_with("`ping`'s arguments do not fit: "),
        "{failed}"
    );
}

#[tokio::test]
async fn a_call_past_its_timeout_fails_as_timed_out() {
    let tool = Tool::host("slow", "Never finishes.", async |_: ToolCall<()>| {
        std::future::pending::<Result<(), Infallible>>().await
    })
    .timeout(Duration::from_millis(10));
    let called = call(&tool, json!({}), "c1".into(), &unused()).await;
    assert_eq!(
        called,
        Err(Failed::new(
            FailKind::Timeout,
            "tool \"slow\" timed out after 10ms"
        ))
    );
}

#[tokio::test]
async fn a_timed_out_call_keeps_its_failure_kind_and_time() {
    let name = RigToolName::new("slow").unwrap();
    let (_, call) = pending(RigToolCall::from_wire(
        "c1",
        RigToolFunction::new(name, json!({})),
    ));
    let slow = Tool::host("slow", "Never finishes.", async |_: ToolCall<()>| {
        std::future::pending::<Result<(), Infallible>>().await
    })
    .timeout(Duration::from_millis(10));
    let tools = HashMap::from([("slow".to_owned(), slow)]);

    let (_, kept) = answer(call, &tools, &unused()).await.unwrap();
    let kept = serde_json::to_value(&kept).unwrap();
    assert_eq!(kept["failure"], "timeout");
    assert_eq!(kept["is_error"], true);
    assert!(kept["elapsed_ms"].as_u64().unwrap() >= 10, "{kept}");
}

#[test]
fn a_failed_call_reaches_rig_with_its_kind_and_message() {
    for (kind, rig) in [
        (FailKind::InvalidArgs, RigToolErrorKind::InvalidArgs),
        (FailKind::NotFound, RigToolErrorKind::NotFound),
        (
            FailKind::PermissionDenied,
            RigToolErrorKind::PermissionDenied,
        ),
        (FailKind::Timeout, RigToolErrorKind::Timeout),
        (FailKind::Other, RigToolErrorKind::Other),
    ] {
        let called: Called = Err(Failed::new(kind, "why"));
        let answered = called.to_rig().unwrap();
        let error = answered.error().expect("a failure");
        assert_eq!((error.kind(), error.message()), (rig, "why"));
    }
}
