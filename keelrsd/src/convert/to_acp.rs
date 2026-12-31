//! What keelrs records, as ACP shows it.

use agent_client_protocol::Error;
use agent_client_protocol::v1::schema::{
    ContentChunk, SessionConfigOption, SessionConfigOptionCategory, SessionConfigSelectOption,
    SessionUpdate, StopReason, ToolCall, ToolCallStatus, ToolCallUpdate, ToolCallUpdateFields,
    ToolKind,
};
use keelrs::Thinking;
use keelrs::event::{AssistantPart, Event, ResultPart, Settled, ToolCallPart, ToolResult};
use serde_json::Value;

use super::{EFFORT, failed};

/// Every thinking level, lowest first.
const LEVELS: [Thinking; 7] = [
    Thinking::Off,
    Thinking::Minimal,
    Thinking::Low,
    Thinking::Medium,
    Thinking::High,
    Thinking::XHigh,
    Thinking::Max,
];

/// What `event` shows the client, in order.
pub(crate) fn event_to_acp(event: &Event) -> Vec<SessionUpdate> {
    match event {
        Event::AssistantMessage(message) => message
            .content
            .iter()
            .filter_map(|part| match part {
                AssistantPart::Text(text) => Some(SessionUpdate::AgentMessageChunk(
                    ContentChunk::new(text.text.clone().into()),
                )),
                AssistantPart::ToolCall(call) => {
                    Some(SessionUpdate::ToolCall(tool_call_to_acp(call)))
                }
                AssistantPart::Reasoning(thought) if !thought.text.is_empty() => {
                    Some(SessionUpdate::AgentThoughtChunk(ContentChunk::new(
                        thought.text.clone().into(),
                    )))
                }
                AssistantPart::Reasoning(_) | AssistantPart::Opaque(_) => None,
            })
            .collect(),
        Event::ToolResult(result) => {
            vec![SessionUpdate::ToolCallUpdate(tool_result_to_acp(result))]
        }
        Event::Created { .. }
        | Event::Dispatched { .. }
        | Event::UserMessage { .. }
        | Event::ToolResultsCommitted {}
        | Event::Settled(_) => Vec::new(),
    }
}

/// How a prompt ends for the client.
pub(crate) fn settled_to_acp(settled: &Settled) -> Result<StopReason, Error> {
    match settled {
        Settled::Replied { .. } => Ok(StopReason::EndTurn),
        Settled::Aborted => Ok(StopReason::Cancelled),
        Settled::Failed { reason } => Err(failed(reason)),
    }
}

/// The session option that offers every level and shows `thinking`.
pub(crate) fn thinking_to_acp(thinking: Thinking) -> SessionConfigOption {
    let levels: Vec<_> = LEVELS
        .into_iter()
        .map(|level| SessionConfigSelectOption::new(level_name(level), level_name(level)))
        .collect();
    SessionConfigOption::select(EFFORT, "Effort", level_name(thinking), levels)
        .category(SessionConfigOptionCategory::ThoughtLevel)
}

fn level_name(level: Thinking) -> String {
    let Ok(Value::String(name)) = serde_json::to_value(level) else {
        unreachable!("a level serializes as a string");
    };
    name
}

fn tool_call_to_acp(call: &ToolCallPart) -> ToolCall {
    let title = match call.arguments.get("command") {
        Some(Value::String(command)) if call.name == "bash" => command,
        _ => &call.name,
    };
    let input = match &call.invalid_arguments {
        Some(sent) => Value::String(sent.clone()),
        None => Value::Object(call.arguments.clone()),
    };
    ToolCall::new(call.id.to_string(), title.clone())
        .kind(tool_kind_to_acp(&call.name))
        .status(ToolCallStatus::InProgress)
        .raw_input(input)
}

fn tool_kind_to_acp(tool: &str) -> ToolKind {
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

fn tool_result_to_acp(result: &ToolResult) -> ToolCallUpdate {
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
