//! What a client sends as keelrs reads it, and what keelrs records as ACP shows it.

use agent_client_protocol::v1::schema::{
    ContentBlock, ContentChunk, SessionId, SessionUpdate, StopReason, SystemPrompt,
    SystemPromptMode, ToolCall, ToolCallStatus, ToolCallUpdate, ToolCallUpdateFields, ToolKind,
};
use agent_client_protocol::{Error, ErrorCode, JsonRpcRequest, JsonRpcResponse};
use keelrs::event::{AssistantPart, Event, ResultPart, Settled, ToolCallPart, ToolResult};
use serde::{Deserialize, Serialize};
use serde_json::Value;

/// `session/set_model`: not in the ACP schema, but clients such as agent-shell
/// send it to an agent that lists no models.
#[derive(Debug, Clone, Serialize, Deserialize, JsonRpcRequest)]
#[request(method = "session/set_model", response = SetModelResponse)]
#[serde(rename_all = "camelCase")]
pub(crate) struct SetModelRequest {
    pub(crate) session_id: SessionId,
    pub(crate) model_id: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, JsonRpcResponse)]
pub(crate) struct SetModelResponse {}

/// An error whose message a client shows its user.
#[expect(clippy::needless_pass_by_value, reason = "`map_err` gives it a value")]
pub(crate) fn failed(reason: impl ToString) -> Error {
    Error::new(ErrorCode::INTERNAL_ERROR, reason.to_string())
}

/// A request keelrsd cannot take, and why.
#[expect(clippy::needless_pass_by_value, reason = "`map_err` gives it a value")]
pub(crate) fn refused(reason: impl ToString) -> Error {
    Error::new(ErrorCode::INVALID_PARAMS, reason.to_string())
}

/// The instructions in `prompt`; empty when the client sent none.
pub(crate) fn instructions(prompt: Option<&SystemPrompt>) -> Result<String, Error> {
    match prompt {
        None => Ok(String::new()),
        Some(prompt) if prompt.mode == SystemPromptMode::Append => text(&prompt.content),
        Some(_) => Err(refused("only the systemPrompt mode `append` is supported")),
    }
}

/// `blocks` as one text, a linked resource as a Markdown link.
pub(crate) fn text(blocks: &[ContentBlock]) -> Result<String, Error> {
    let texts: Vec<String> = blocks
        .iter()
        .map(|block| match block {
            ContentBlock::Text(text) => Ok(text.text.clone()),
            ContentBlock::ResourceLink(link) => Ok(format!("[{}]({})", link.name, link.uri)),
            _ => Err(refused("only text and resource links are supported")),
        })
        .collect::<Result<_, _>>()?;
    Ok(texts.join("\n"))
}

/// What `event` shows the client, in order.
pub(crate) fn updates(event: &Event) -> Vec<SessionUpdate> {
    match event {
        Event::AssistantMessage(message) => message
            .content
            .iter()
            .filter_map(|part| match part {
                AssistantPart::Text(text) => Some(SessionUpdate::AgentMessageChunk(
                    ContentChunk::new(text.text.clone().into()),
                )),
                AssistantPart::ToolCall(call) => Some(SessionUpdate::ToolCall(tool_call(call))),
                AssistantPart::Reasoning(_) | AssistantPart::Opaque(_) => None,
            })
            .collect(),
        Event::ToolResult(result) => vec![SessionUpdate::ToolCallUpdate(tool_result(result))],
        Event::Created { .. }
        | Event::Dispatched { .. }
        | Event::UserMessage { .. }
        | Event::ToolResultsCommitted {}
        | Event::Settled(_) => Vec::new(),
    }
}

/// How a prompt ends for the client.
pub(crate) fn stop_reason(settled: &Settled) -> Result<StopReason, Error> {
    match settled {
        Settled::Replied { .. } => Ok(StopReason::EndTurn),
        Settled::Aborted => Ok(StopReason::Cancelled),
        Settled::Failed { reason } => Err(failed(reason)),
    }
}

fn tool_call(call: &ToolCallPart) -> ToolCall {
    let title = match call.arguments.get("command") {
        Some(Value::String(command)) if call.name == "bash" => command,
        _ => &call.name,
    };
    let input = match &call.invalid_arguments {
        Some(sent) => Value::String(sent.clone()),
        None => Value::Object(call.arguments.clone()),
    };
    ToolCall::new(call.id.to_string(), title.clone())
        .kind(kind(&call.name))
        .status(ToolCallStatus::InProgress)
        .raw_input(input)
}

fn kind(tool: &str) -> ToolKind {
    match tool {
        "bash" => ToolKind::Execute,
        "read" => ToolKind::Read,
        "write" | "edit" => ToolKind::Edit,
        "grep" | "glob" => ToolKind::Search,
        "delete" => ToolKind::Delete,
        "move" => ToolKind::Move,
        _ => ToolKind::Other,
    }
}

fn tool_result(result: &ToolResult) -> ToolCallUpdate {
    let output = result.content.iter().map(|part| match part {
        ResultPart::Text { text } => text.clone().into(),
        ResultPart::Json { value } => value.to_string().into(),
    });
    let status = if result.is_error {
        ToolCallStatus::Failed
    } else {
        ToolCallStatus::Completed
    };
    ToolCallUpdate::new(
        result.call.to_string(),
        ToolCallUpdateFields::new()
            .content(output.collect::<Vec<_>>())
            .status(status),
    )
}
