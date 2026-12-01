//! The messages a run accepted, rebuilt from the events, and how tool
//! results join the history.

use std::sync::Arc;

use derive_more::{From, Into};
use rig_core::conversation::pairing;
use rig_core::message::{
    AssistantContent as RigAssistantContent, CallId as RigCallId, Message as RigMessage,
    ToolResult as RigToolResult, UserContent as RigUserContent,
};

use super::convert::{self, ToRig as _};
use crate::event::Event;

/// One message of the history a run reads; opaque so Rig's type stays in this module.
#[derive(Debug, Clone, From, Into)]
pub(crate) struct Message(Arc<RigMessage>);

/// Adds a message or tool result to `history`, as the next run reads it;
/// any other event leaves it unchanged. Fails on a stored value Rig refuses.
pub(crate) fn record(history: &mut Vec<Message>, event: &Event) -> Result<(), String> {
    match event {
        Event::UserMessage { content } => {
            let content = content.to_rig()?;
            history.push(Message(Arc::new(RigMessage::User { content })));
        }
        Event::AssistantMessage(message) => {
            let message = RigMessage::Assistant(message.to_rig()?);
            history.push(Message(Arc::new(message)));
        }
        Event::ToolResult(result) => {
            let calls = last_calls(history);
            // Every result answers a call of the last answer; it takes that
            // call's exact id, a Rig-issued one included.
            let wire = result.call.to_string();
            let id = calls
                .iter()
                .find(|id| id.wire() == wire)
                .cloned()
                .ok_or_else(|| {
                    format!("a tool result for `{}`, which no call made", result.call)
                })?;
            push_result(history, &calls, convert::tool_result_to_rig(result, id)?);
        }
        _ => {}
    }
    Ok(())
}

/// The ids of the tool calls of the last assistant message, in call order.
fn last_calls(history: &[Message]) -> Vec<RigCallId> {
    history
        .iter()
        .rev()
        .find_map(|m| match m.0.as_ref() {
            RigMessage::Assistant(reply) => Some(
                reply
                    .content
                    .iter()
                    .filter_map(|item| match item {
                        RigAssistantContent::ToolCall(call) => Some(call.id.clone()),
                        _ => None,
                    })
                    .collect(),
            ),
            _ => None,
        })
        .unwrap_or_default()
}

/// Adds `part` to `history`: into the tool results that follow the last
/// assistant message, kept in its call `order`, or as a new user message.
fn push_result(history: &mut Vec<Message>, order: &[RigCallId], part: RigToolResult) {
    let rank = |id: &RigCallId| {
        order
            .iter()
            .position(|call| call == id)
            .unwrap_or(usize::MAX)
    };
    // Only a non-empty message of nothing but tool results takes more of them.
    let results_last = matches!(
        history.last().map(|m| m.0.as_ref()),
        Some(RigMessage::User { content })
            if !content.is_empty()
                && content.iter().all(|c| matches!(c, RigUserContent::ToolResult(_)))
    );
    if !results_last {
        history.push(Message(Arc::new(RigMessage::User {
            content: Vec::new(),
        })));
    }
    let last = history.last_mut().expect("pushed above");
    // Copies the message only while another history shares it.
    if let RigMessage::User { content } = Arc::make_mut(&mut last.0) {
        let mine = rank(&part.call);
        let at = content
            .iter()
            .position(|c| matches!(c, RigUserContent::ToolResult(r) if rank(&r.call) > mine))
            .unwrap_or(content.len());
        content.insert(at, RigUserContent::ToolResult(part));
    }
}

/// A result saying `why` for each tool call at the end of `history` that has none,
/// then `ToolResultsCommitted`: providers reject a call left unanswered.
pub(crate) fn close_pending(history: &[Message], why: &str) -> Vec<Event> {
    let messages: Vec<&RigMessage> = history.iter().map(|m| m.0.as_ref()).collect();
    let calls = pairing::pending_calls(&messages);
    let RigMessage::User { content } = pairing::close_pending_with(&calls, why) else {
        unreachable!("close_pending_with builds a user message");
    };
    convert::user_to_events(&content).expect("a closing result is text")
}
