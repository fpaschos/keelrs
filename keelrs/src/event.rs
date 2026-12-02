//! keelrs's canonical events: the source of truth for an agent instance (ADR 0004).
//!
//! A store keeps each one as its `type` and its fields as JSON
//! ([`StoredEvent`]). That JSON is a contract: every type here follows
//! [ADR 0010](../../docs/adr/0010-one-json-style-for-serialized-shapes.md),
//! and mirrors a Rig type rather than storing it; `agent::rig` converts.

use derive_more::{Display, From, Into};
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

use crate::Outcome;
use crate::agent::SettledValue;
use crate::builtin::structured::StructuredSpec;
use crate::store::StoredEvent;
use crate::tool::FailKind;

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "type", content = "event", rename_all = "snake_case")]
#[expect(
    clippy::large_enum_variant,
    reason = "few events per turn, held briefly; `assistant_message` is the common variant, so a `Box` would only add an allocation"
)]
pub(crate) enum Event {
    /// The instance began, with its data as JSON: always its stream's first event.
    Created { data: Value },
    /// A message was dispatched: kept before its receipt is returned.
    Dispatched {
        text: String,
        /// The structured result it asks for, if any.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        structured: Option<StructuredSpec>,
    },
    /// A user message the run accepted: the prompt (with the structured
    /// footer), or a re-ask.
    UserMessage { content: Vec<UserPart> },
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
pub(crate) enum Settled {
    Replied {
        text: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        structured: Option<Value>,
    },
    Failed {
        reason: String,
    },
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
pub(crate) struct CallId(String);

/// A fingerprint of a block's canonical form, as 16 hex digits.
#[derive(Debug, Clone, Default, PartialEq, Eq, Display, From, Into, Serialize, Deserialize)]
#[serde(transparent)]
pub(crate) struct Fingerprint(String);

/// One part of a user message.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub(crate) enum UserPart {
    Text { text: String },
}

/// One model answer, with what it cost and how long it took.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub(crate) struct AssistantMessage {
    pub(crate) content: Vec<AssistantPart>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(crate) origin: Option<Origin>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(crate) stop: Option<Stop>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(crate) usage: Option<Usage>,
    pub(crate) elapsed_ms: u64,
}

/// One block of a model answer, in the order the provider gave them.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub(crate) enum AssistantPart {
    Text(TextPart),
    Reasoning(ReasoningPart),
    ToolCall(ToolCallPart),
    Opaque(OpaquePart),
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub(crate) struct TextPart {
    pub(crate) text: String,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub(crate) citations: Vec<Citation>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(crate) native: Option<Native>,
}

/// Reasoning the model showed; `text` is empty when it is redacted.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub(crate) struct ReasoningPart {
    pub(crate) text: String,
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub(crate) redacted: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(crate) native: Option<Native>,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub(crate) struct ToolCallPart {
    pub(crate) id: CallId,
    /// Whether Rig issued `id`, for a call the provider sent without one.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub(crate) local_id: bool,
    pub(crate) name: String,
    pub(crate) arguments: Map<String, Value>,
    /// The arguments as sent, when they were not a JSON object.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(crate) invalid_arguments: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(crate) native: Option<Native>,
}

/// A provider item with no canonical meaning, which only its API reads.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub(crate) struct OpaquePart {
    pub(crate) item: Value,
    /// Whether the item goes back to the model that produced it.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub(crate) replay: bool,
}

/// The provider item a block was decoded from, verbatim.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub(crate) struct Native {
    pub(crate) item: Value,
    /// The block's fingerprint when it was decoded; an edited block no longer matches.
    pub(crate) fingerprint: Fingerprint,
    /// The call as it was decoded, when it holds floats: what an edit is told by.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(crate) baseline: Option<Value>,
    /// Whether the block was edited after it was decoded.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub(crate) edited: bool,
    /// Where `item` keeps its reasoning blob, as a JSON pointer such as `/signature`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(crate) blob_slot: Option<String>,
}

/// Which wire, provider and model produced an answer.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub(crate) struct Origin {
    pub(crate) api: String,
    pub(crate) provider: String,
    /// The model the request named.
    pub(crate) model: String,
    /// The model the provider reported.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(crate) response_model: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(crate) response_id: Option<String>,
    /// The fingerprint of the request's tools and system prompt.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(crate) context: Option<Fingerprint>,
}

/// How an answer ended. Its shape (`"stop"`, `{"error": "…"}`) is fixed by
/// the ticket that settled the catalog (ADR 0010 rule H).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
#[expect(
    clippy::enum_variant_names,
    reason = "the ticket fixes the value `\"stop\"`"
)]
pub(crate) enum Stop {
    Stop,
    Length,
    ToolUse,
    Error(String),
    Aborted(String),
}

/// The tokens one model call used; `None` where the provider did not say.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub(crate) struct Usage {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(crate) input: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(crate) output: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(crate) cached_input: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(crate) cache_creation_input: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(crate) reasoning: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(crate) cost: Option<Cost>,
}

/// What one model call cost in USD, as Rig gave it at call time.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub(crate) struct Cost {
    pub(crate) total: f64,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(crate) input: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(crate) output: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(crate) cache_read: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(crate) cache_write: Option<f64>,
    /// Whether a part had no price, so `total` is a lower bound.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub(crate) incomplete: bool,
}

/// What a provider says supports a span of a text, or the whole text.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub(crate) struct Citation {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(crate) span: Option<Span>,
    pub(crate) sources: Vec<Source>,
}

/// A range, end exclusive: bytes of a text, or blocks of a search result.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct Span {
    pub(crate) start: u64,
    pub(crate) end: u64,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub(crate) struct Source {
    pub(crate) location: Location,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) title: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) cited_text: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) confidence: Option<f32>,
}

/// Where a cited source is.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub(crate) enum Location {
    Document {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        index: Option<u32>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        id: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        within: Option<Within>,
    },
    Url {
        url: String,
    },
    File {
        file_id: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        filename: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        container_id: Option<String>,
    },
    SearchResult {
        index: u32,
        source: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        blocks: Option<Span>,
    },
    ToolOutput {
        id: String,
    },
}

/// A range of a document, in its `unit`, end exclusive.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct Within {
    pub(crate) unit: Unit,
    pub(crate) start: u64,
    pub(crate) end: u64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum Unit {
    Chars,
    Pages,
    Blocks,
}

/// One tool call's result, how long it ran, and why it failed.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub(crate) struct ToolResult {
    /// The id of the call it answers.
    pub(crate) call: CallId,
    pub(crate) name: String,
    pub(crate) content: Vec<ResultPart>,
    /// Whether the tool failed, was refused, or never ran: `content` says why.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub(crate) is_error: bool,
    pub(crate) elapsed_ms: u64,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(crate) failure: Option<FailKind>,
}

/// One part of a tool result.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub(crate) enum ResultPart {
    Text { text: String },
    Json { value: Value },
}

impl Event {
    /// The event's `type` and its fields, as a [`StoredEvent`] holds them.
    pub(crate) fn to_parts(&self) -> (String, Value) {
        let Ok(Value::Object(mut tagged)) = serde_json::to_value(self) else {
            unreachable!("an adjacently tagged enum serializes as an object");
        };
        let Some(Value::String(kind)) = tagged.remove("type") else {
            unreachable!("every event has a type");
        };
        (kind, tagged.remove("event").unwrap_or(Value::Null))
    }

    /// The typed event a store gave back; moves its JSON rather than copying it.
    pub(crate) fn of(stored: StoredEvent) -> Result<Self, String> {
        let at = format!("event {} (`{}`)", stored.seq, stored.kind);
        let mut tagged = serde_json::Map::new();
        tagged.insert("type".to_owned(), Value::String(stored.kind));
        tagged.insert("event".to_owned(), stored.event);
        serde_json::from_value(Value::Object(tagged)).map_err(|e| format!("{at}: {e}"))
    }
}
