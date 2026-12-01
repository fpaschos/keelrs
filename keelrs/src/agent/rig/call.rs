//! How one tool call runs: the schema refusal, decoding, the run and the
//! timeout, and what Rig is answered with.

use std::collections::HashMap;

use rig_agent::run::{PendingToolCall as RigPendingToolCall, ToolAnswer as RigToolAnswer};
use rig_core::message::{
    ToolCall as RigToolCall, ToolFunction as RigToolFunction, UserContent as RigUserContent,
};
use rig_core::tool::feedback::{
    arguments_refusal, invalid_arguments_feedback, tool_result_message,
};
use serde_json::Value;
use tokio::time::Instant;

use super::convert::{self, ToEvent as _};
use crate::Tool;
use crate::event::ToolResult;
use crate::sandbox::Sandbox;
use crate::tool::{Called, FailKind, Failed};

/// A call's answer for Rig, and the event that keeps its result.
pub(super) type Answered = (RigToolAnswer, ToolResult);

/// Runs one call with its pinned tool and answers it; a model mistake is an
/// error result the model reads, never a failed run.
pub(super) async fn answer(
    call: RigPendingToolCall,
    tools: &HashMap<String, Tool>,
    sandbox: &Sandbox,
) -> Result<Answered, String> {
    let exec = match call {
        RigPendingToolCall::Execute(call) => call,
        // Arguments that are not a JSON object: Rig's default feedback asks for a retry.
        RigPendingToolCall::Malformed(call) => {
            let feedback = invalid_arguments_feedback(call.name().as_str(), call.raw_arguments());
            let RigUserContent::ToolResult(part) =
                tool_result_message(call.id().clone(), call.name().clone(), feedback)
            else {
                unreachable!("tool_result_message builds a tool result")
            };
            let event = ToolResult {
                failure: Some(FailKind::InvalidArgs),
                ..part.to_event()?
            };
            return Ok((call.answer(None), event));
        }
        other => return Err(format!("unsupported tool call {other:?}")),
    };
    // The run only emits calls the pinned turn setup declared.
    let tool = tools
        .get(&**exec.name())
        .ok_or_else(|| format!("tool \"{}\" was not declared this turn", exec.name()))?;
    let id = exec.id().wire().into_owned();
    let started = Instant::now();
    let called = self::call(tool, exec.arguments(), id, sandbox).await;
    let failure = called.as_ref().err().map(|f| f.kind);
    let result = convert::called_to_rig(called)?;
    let part = exec.tool_call().answer(&result);
    let event = ToolResult {
        elapsed_ms: convert::millis(started.elapsed()),
        failure,
        ..part.to_event()?
    };
    Ok((exec.answer(result), event))
}

/// Runs one call of `tool` exactly as a turn does: the schema refusal,
/// decoding, the run, the timeout. What the model reads is `Ok` or `Err`.
pub(crate) async fn call(tool: &Tool, arguments: Value, id: String, sandbox: &Sandbox) -> Called {
    // Rebuilt from the name and arguments: Rig answers a call with unparsed
    // arguments as malformed, so one that reaches a tool never has them.
    let name =
        convert::tool_name_to_rig(&tool.name).map_err(|e| Failed::new(FailKind::Other, e))?;
    let rig_call = RigToolCall::from_wire(id.clone(), RigToolFunction::new(name, arguments));
    if let Some(refusal) = arguments_refusal(&tool.schema, &rig_call) {
        return Err(Failed::new(FailKind::InvalidArgs, refusal));
    }
    // The object the refusal checked, as a turn's `ExecCall::arguments` gives it.
    let arguments = Value::Object(rig_call.function.arguments);
    let running = (tool.run)(arguments, id, sandbox.clone());
    match tool.timeout {
        Some(limit) => tokio::time::timeout(limit, running)
            .await
            .unwrap_or_else(|_| {
                let message = format!("tool \"{}\" timed out after {limit:?}", tool.name);
                Err(Failed::new(FailKind::Timeout, message))
            }),
        None => running.await,
    }
}

/// The JSON schema the model is sent for a tool's `Args`; `()` takes an
/// empty object.
pub(crate) fn args_schema<Args: schemars::JsonSchema>() -> serde_json::Value {
    let schema = rig_core::tool::args_schema::<Args>();
    if schema.get("type").and_then(|t| t.as_str()) == Some("null") {
        return serde_json::json!({"type": "object", "properties": {}, "additionalProperties": false});
    }
    schema
}
