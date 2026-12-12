//! keelrs's canonical events: the source of truth for an agent instance (ADR 0004).
//!
//! A store keeps each one in a [`StoredEvent`](crate::store::StoredEvent),
//! as its `type` and its fields as JSON. That JSON is a contract: every type
//! here follows
//! [ADR 0010](../../docs/adr/0010-one-json-style-for-serialized-shapes.md),
//! and mirrors a Rig type rather than storing it; `agent::rig` converts.
//!
//! No type here is `#[non_exhaustive]`: an adapter matches the events a
//! subscription gives out, and a new event breaks its build, not its
//! runtime (ADR 0011).

use derive_more::{Display, From, Into};
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

use crate::Outcome;
use crate::agent::SettledValue;
pub use crate::builtin::structured::StructuredSpec;
use crate::store::Seq;
pub use crate::tool::FailKind;

/// One fact about an agent instance, as its event stream keeps it.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", content = "event", rename_all = "snake_case")]
#[expect(
    clippy::large_enum_variant,
    reason = "few events per turn, held briefly; `assistant_message` is the common variant, so a `Box` would only add an allocation"
)]
pub enum Event {
    /// The instance began, with its data as JSON: always its stream's first event.
    Created {
        /// The data, as JSON.
        data: Value,
    },
    /// A message was dispatched: kept before its receipt is returned.
    Dispatched {
        /// The message's text.
        text: String,
        /// The structured result it asks for, if any.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        structured: Option<StructuredSpec>,
    },
    /// A user message the run accepted: the dispatched message's text (with
    /// the structured footer), or a re-ask.
    UserMessage {
        /// The message's parts, in order.
        content: Vec<UserPart>,
    },
    /// One model answer.
    AssistantMessage(AssistantMessage),
    /// One tool call's result, kept as it finishes.
    ToolResult(ToolResult),
    /// The last result of one answer's calls is in: they go back to the model together.
    ToolResultsCommitted {},
    /// The dispatched message settled.
    Settled(Settled),
}

/// How a dispatched message settled; the fold maps it to and from
/// `Result<SettledValue, Outcome>`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "outcome", rename_all = "snake_case")]
pub enum Settled {
    /// The run ended with a reply.
    Replied {
        /// The final assistant text; empty when there is none.
        text: String,
        /// The structured result, when the message asked for one.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        structured: Option<Value>,
    },
    /// The run failed.
    Failed {
        /// Why, as plain text.
        reason: String,
    },
    /// The dispatch was aborted before it settled.
    Aborted,
}

impl From<Result<SettledValue, Outcome>> for Settled {
    fn from(result: Result<SettledValue, Outcome>) -> Self {
        match result {
            Ok(SettledValue { text, structured }) => Self::Replied { text, structured },
            Err(Outcome::Failed { reason }) => Self::Failed { reason },
            Err(Outcome::Aborted) => Self::Aborted,
        }
    }
}

impl From<Settled> for Result<SettledValue, Outcome> {
    fn from(settled: Settled) -> Self {
        match settled {
            Settled::Replied { text, structured } => Ok(SettledValue { text, structured }),
            Settled::Failed { reason } => Err(Outcome::Failed { reason }),
            Settled::Aborted => Err(Outcome::Aborted),
        }
    }
}

/// A tool call's id, as the provider sent it (or the UUID Rig issued).
#[derive(Debug, Clone, Default, PartialEq, Eq, Display, From, Into, Serialize, Deserialize)]
#[serde(transparent)]
pub struct CallId(String);

/// A fingerprint of a block's canonical form, as 16 hex digits.
#[derive(Debug, Clone, Default, PartialEq, Eq, Display, From, Into, Serialize, Deserialize)]
#[serde(transparent)]
pub struct Fingerprint(String);

/// One part of a user message.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum UserPart {
    /// Plain text.
    Text {
        /// The text.
        text: String,
    },
}

/// One model answer, with what it cost and how long it took.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct AssistantMessage {
    /// The answer's blocks, in order.
    pub content: Vec<AssistantPart>,
    /// Which wire, provider and model produced it.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub origin: Option<Origin>,
    /// How it ended.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub stop: Option<Stop>,
    /// The tokens it used and what it cost.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub usage: Option<Usage>,
    /// How long the model call took, in ms.
    pub elapsed_ms: u64,
}

/// One block of a model answer, in the order the provider gave them.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum AssistantPart {
    /// Text the model wrote.
    Text(TextPart),
    /// Reasoning the model showed.
    Reasoning(ReasoningPart),
    /// A tool call the model asked for.
    ToolCall(ToolCallPart),
    /// A provider item keelrs keeps but does not read.
    Opaque(OpaquePart),
}

/// Text the model wrote, with what supports it.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct TextPart {
    /// The text.
    pub text: String,
    /// What supports the text, or a span of it.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub citations: Vec<Citation>,
    /// The provider item it was decoded from.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub native: Option<Native>,
}

/// Reasoning the model showed; `text` is empty when it is redacted.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct ReasoningPart {
    /// The reasoning; empty when it is redacted.
    pub text: String,
    /// Whether the provider redacted it.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub redacted: bool,
    /// The provider item it was decoded from.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub native: Option<Native>,
}

/// A tool call the model asked for.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct ToolCallPart {
    /// The call's id.
    pub id: CallId,
    /// Whether Rig issued `id`, for a call the provider sent without one.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub local_id: bool,
    /// The tool's name.
    pub name: String,
    /// The arguments, as a JSON object.
    pub arguments: Map<String, Value>,
    /// The arguments as sent, when they were not a JSON object.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub invalid_arguments: Option<String>,
    /// The provider item it was decoded from.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub native: Option<Native>,
}

/// A provider item with no canonical meaning, which only its API reads.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct OpaquePart {
    /// The provider item, verbatim.
    pub item: Value,
    /// Whether the item goes back to the model that produced it.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub replay: bool,
}

/// The provider item a block was decoded from, verbatim.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Native {
    /// The provider item, verbatim.
    pub item: Value,
    /// The block's fingerprint when it was decoded; an edited block no longer matches.
    pub fingerprint: Fingerprint,
    /// The call as it was decoded, when it holds floats: what an edit is told by.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub baseline: Option<Value>,
    /// Whether the block was edited after it was decoded.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub edited: bool,
    /// Where `item` keeps its reasoning blob, as a JSON pointer such as `/signature`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub blob_slot: Option<String>,
}

/// Which wire, provider and model produced an answer.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Origin {
    /// The wire API the call used.
    pub api: String,
    /// The provider the call went to.
    pub provider: String,
    /// The model the request named.
    pub model: String,
    /// The model the provider reported.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub response_model: Option<String>,
    /// The provider's id for the response.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub response_id: Option<String>,
    /// The fingerprint of the request's tools and system prompt.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub context: Option<Fingerprint>,
}

/// How an answer ended. Its shape (`"stop"`, `{"error": "…"}`) is fixed by
/// the ticket that settled the catalog (ADR 0010 rule H).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Stop {
    /// The model finished its answer.
    Stop,
    /// The answer reached the output token limit.
    Length,
    /// The model stopped to call tools.
    ToolUse,
    /// The provider reported an error: its message.
    Error(String),
    /// The call was aborted: why.
    Aborted(String),
}

/// The tokens one model call used; `None` where the provider did not say.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Usage {
    /// Input tokens.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub input: Option<u64>,
    /// Output tokens.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub output: Option<u64>,
    /// Input tokens read from the provider's cache.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub cached_input: Option<u64>,
    /// Input tokens written to the provider's cache.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub cache_creation_input: Option<u64>,
    /// Output tokens spent on reasoning.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub reasoning: Option<u64>,
    /// What the call cost.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub cost: Option<Cost>,
}

/// What one model call cost in USD, as Rig gave it at call time.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Cost {
    /// The whole cost.
    pub total: f64,
    /// The cost of the input tokens.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub input: Option<f64>,
    /// The cost of the output tokens.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub output: Option<f64>,
    /// The cost of the tokens read from the cache.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub cache_read: Option<f64>,
    /// The cost of the tokens written to the cache.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub cache_write: Option<f64>,
    /// Whether a part had no price, so `total` is a lower bound.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub incomplete: bool,
}

/// What a provider says supports a span of a text, or the whole text.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Citation {
    /// The span of the text it supports; `None` for the whole text.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub span: Option<Span>,
    /// Where the support comes from.
    pub sources: Vec<Source>,
}

/// A range, end exclusive: bytes of a text, or blocks of a search result.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Span {
    /// The first position.
    pub start: u64,
    /// The position after the last.
    pub end: u64,
}

/// One source a citation points to.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Source {
    /// Where it is.
    pub location: Location,
    /// Its title.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub title: Option<String>,
    /// The text it cites.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cited_text: Option<String>,
    /// How sure the provider is, when it says.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub confidence: Option<f32>,
}

/// Where a cited source is.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum Location {
    /// A document sent with the request.
    Document {
        /// Its position in the request.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        index: Option<u32>,
        /// Its id.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        id: Option<String>,
        /// The range it cites.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        within: Option<Within>,
    },
    /// A web page.
    Url {
        /// Its URL.
        url: String,
    },
    /// A file the provider holds.
    File {
        /// The provider's id for the file.
        file_id: String,
        /// The file's name.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        filename: Option<String>,
        /// The container that holds the file.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        container_id: Option<String>,
    },
    /// A search result sent with the request.
    SearchResult {
        /// Its position in the request.
        index: u32,
        /// Where the result came from.
        source: String,
        /// The blocks it cites.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        blocks: Option<Span>,
    },
    /// The output of a tool the provider ran.
    ToolOutput {
        /// The output's id.
        id: String,
    },
}

/// A range of a document, in its `unit`, end exclusive.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct Within {
    /// What `start` and `end` count.
    pub unit: Unit,
    /// The first position.
    pub start: u64,
    /// The position after the last.
    pub end: u64,
}

/// What a document range counts.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Unit {
    /// Characters.
    Chars,
    /// Pages.
    Pages,
    /// Content blocks.
    Blocks,
}

/// One tool call's result, how long it ran, and why it failed.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct ToolResult {
    /// The id of the call it answers.
    pub call: CallId,
    /// The tool's name.
    pub name: String,
    /// What the tool gave back.
    pub content: Vec<ResultPart>,
    /// Whether the tool failed, was refused, or never ran: `content` says why.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub is_error: bool,
    /// How long the call ran, in ms.
    pub elapsed_ms: u64,
    /// Why it failed, when it did.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub failure: Option<FailKind>,
}

/// One part of a tool result.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum ResultPart {
    /// Plain text.
    Text {
        /// The text.
        text: String,
    },
    /// A JSON value.
    Json {
        /// The value.
        value: Value,
    },
}

impl Event {
    /// The event's `type` and its fields: a store's two columns.
    pub(crate) fn to_parts(&self) -> (String, Value) {
        let Ok(Value::Object(mut tagged)) = serde_json::to_value(self) else {
            unreachable!("an adjacently tagged enum serializes as an object");
        };
        let Some(Value::String(kind)) = tagged.remove("type") else {
            unreachable!("every event has a type");
        };
        (kind, tagged.remove("event").unwrap_or(Value::Null))
    }

    /// The typed event at `seq` from a store's two columns, `kind` and
    /// `event`; moves its JSON rather than copying it.
    pub(crate) fn of(seq: Seq, kind: String, event: Value) -> Result<Self, String> {
        let at = format!("event {seq} (`{kind}`)");
        let mut tagged = serde_json::Map::new();
        tagged.insert("type".to_owned(), Value::String(kind));
        tagged.insert("event".to_owned(), event);
        serde_json::from_value(Value::Object(tagged)).map_err(|e| format!("{at}: {e}"))
    }
}
