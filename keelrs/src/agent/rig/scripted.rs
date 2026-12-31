//! The Rig side of [`ScriptedModel`](crate::testing::ScriptedModel): a
//! transport over rig-core's `MockScript` that answers each turn from a
//! script and keeps what each turn sent.

use std::collections::VecDeque;
use std::sync::Arc;

use parking_lot::Mutex;
use rig_core::completion::CompletionRequest as RigCompletionRequest;
use rig_core::driver::{
    Exchange as RigExchange, Model as RigModel, Opening as RigOpening, Transport as RigTransport,
};
use rig_core::error::ProviderError as RigProviderError;
use rig_core::message::{
    AssistantContent as RigAssistantContent, Message as RigMessage, ToolCall as RigToolCall,
    ToolFunction as RigToolFunction, ToolName as RigToolName,
    ToolResultContent as RigToolResultContent, UserContent as RigUserContent,
};
use rig_core::test_utils::{
    MockFrame as RigMockFrame, MockRuntime as RigMockRuntime, MockScript as RigMockScript,
    MockTurn as RigMockTurn,
};
use serde_json::Value;

use super::Connect;
use crate::testing::Request;

/// A script of turns and the requests they got; clones share both.
#[derive(Debug, Clone, Default)]
pub(crate) struct Script(Arc<Mutex<State>>);

#[derive(Debug, Default)]
struct State {
    turns: VecDeque<Turn>,
    /// What each turn sent, as plain data.
    requests: Vec<Request>,
}

#[derive(Debug)]
enum Turn {
    Reply(Box<RigMockTurn>),
    /// A turn that never ends.
    Hang,
}

impl Script {
    /// Adds a turn that replies with `text`.
    pub(crate) fn reply(&self, text: String) {
        self.then(Turn::Reply(Box::new(RigMockTurn::text(text))));
    }

    /// Adds a turn that calls each `(id, tool, arguments)`, in order; panics
    /// on a tool name a model cannot call.
    pub(crate) fn calls<const N: usize>(&self, calls: [(&str, &str, Value); N]) {
        let contents = calls.map(|(id, tool, arguments)| {
            let name = RigToolName::new(tool).expect("a tool name a model can call");
            RigAssistantContent::ToolCall(RigToolCall::from_wire(
                id,
                RigToolFunction::new(name, arguments),
            ))
        });
        self.then(Turn::Reply(Box::new(RigMockTurn::from_contents(contents))));
    }

    /// Adds a turn that never ends.
    pub(crate) fn hang(&self) {
        self.then(Turn::Hang);
    }

    /// What each turn so far sent the model, in order.
    pub(crate) fn requests(&self) -> Vec<Request> {
        self.0.lock().requests.clone()
    }

    /// Connects every declared model to this script.
    pub(crate) fn connect(&self) -> Connect {
        let script = self.clone();
        Arc::new(move |model| {
            let (script, model) = (script.clone(), model.id.clone());
            Ok(RigModel::new(RigMockScript::default(), Connection { script, model }).erase())
        })
    }

    fn then(&self, turn: Turn) {
        self.0.lock().turns.push_back(turn);
    }
}

/// One connection to the script, for the declared model `model`.
#[derive(Clone)]
struct Connection {
    script: Script,
    model: String,
}

impl RigTransport<RigMockScript> for Connection {
    fn send(
        &self,
        request: RigCompletionRequest,
        exchange: RigExchange,
    ) -> RigOpening<RigMockFrame> {
        let turn = {
            let mut state = self.script.0.lock();
            state.requests.push(self::request(&self.model, &request));
            state.turns.pop_front()
        };
        match turn {
            None => RigOpening::failed(RigProviderError::Provider(
                "the scripted model has no turn left".to_owned(),
            )),
            Some(Turn::Hang) => RigOpening::new(std::future::pending()),
            // rig-core's runtime answers one turn; it takes no turns once built.
            Some(Turn::Reply(turn)) => {
                RigModel::<RigMockScript, RigMockRuntime>::from_turns([*turn])
                    .transport
                    .send(request, exchange)
            }
        }
    }
}

/// What `request` sent the declared `model`, as plain data.
fn request(model: &str, request: &RigCompletionRequest) -> Request {
    let mut instructions = None;
    let mut messages = Vec::new();
    for message in &request.chat_history {
        match message.as_ref() {
            RigMessage::System { content } => instructions = Some(content.clone()),
            RigMessage::User { content } => messages.extend(content.iter().map(user_part)),
            RigMessage::Assistant(reply) => {
                messages.extend(reply.content.iter().map(assistant_part));
            }
        }
    }
    // A definition serializes as `{name, description, parameters}`.
    let tools = request
        .tools
        .iter()
        .map(|tool| serde_json::to_value(&**tool).expect("a tool definition serializes"))
        .collect();
    Request {
        model: model.to_owned(),
        instructions,
        messages,
        tools,
    }
}

fn user_part(content: &RigUserContent) -> String {
    match content {
        RigUserContent::Text(text) => text.text.clone(),
        RigUserContent::ToolResult(result) => {
            let text: String = result
                .content
                .iter()
                .map(|c| match c {
                    RigToolResultContent::Text(t) => t.text.clone(),
                    RigToolResultContent::Json { value } => value.to_string(),
                    image @ RigToolResultContent::Image(_) => format!("{image:?}"),
                })
                .collect();
            let kind = if result.is_error { "error" } else { "result" };
            format!("{kind}:{text}")
        }
        other => format!("{other:?}"),
    }
}

fn assistant_part(content: &RigAssistantContent) -> String {
    match content {
        RigAssistantContent::Text(text) => text.text.clone(),
        RigAssistantContent::ToolCall(call) => format!("call:{}", call.function.name),
        other => format!("{other:?}"),
    }
}
