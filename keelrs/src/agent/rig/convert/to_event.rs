//! Rig → keelrs: every [`ToEvent`] impl.

use rig_core::completion::{Cost as RigCost, Usage as RigUsage};
use rig_core::message::{
    AssistantContent as RigAssistantContent, AssistantMessage as RigAssistantMessage,
    Citation as RigCitation, DocumentRange as RigDocumentRange, Fingerprint as RigFingerprint,
    Native as RigNative, Origin as RigOrigin, Source as RigSource,
    SourceLocation as RigSourceLocation, StopReason as RigStopReason, ToolResult as RigToolResult,
    ToolResultContent as RigToolResultContent, UserContent as RigUserContent,
};
use serde_json::Value;

use super::ToEvent;
use crate::event::{
    AssistantMessage, AssistantPart, CallId, Citation, Cost, Event, Fingerprint, Location, Native,
    OpaquePart, Origin, ReasoningPart, ResultPart, Source, Span, Stop, TextPart, ToolCallPart,
    ToolResult, Unit, Usage, UserPart, Within,
};

/// The events for a user message Rig committed: its tool results, closed by
/// `ToolResultsCommitted`, then its text as a `UserMessage`.
pub(in crate::agent::rig) fn user_to_events(
    content: &[RigUserContent],
) -> Result<Vec<Event>, String> {
    let mut results = Vec::new();
    let mut text = Vec::new();
    for item in content {
        match item {
            RigUserContent::Text(part) => text.push(UserPart::Text {
                text: part.text.clone(),
            }),
            RigUserContent::ToolResult(result) => {
                results.push(Event::ToolResult(result.to_event()?))
            }
            RigUserContent::Image(_) => return Err(unkept("image content")),
            RigUserContent::Audio(_) => return Err(unkept("audio content")),
            RigUserContent::Video(_) => return Err(unkept("video content")),
            RigUserContent::Document(_) => return Err(unkept("document content")),
        }
    }
    if !results.is_empty() {
        results.push(Event::ToolResultsCommitted {});
    }
    if !text.is_empty() {
        results.push(Event::UserMessage { content: text });
    }
    Ok(results)
}

/// A model answer without its call's usage and time, which its caller sets.
impl ToEvent for RigAssistantMessage {
    type Output = AssistantMessage;
    fn to_event(&self) -> Result<AssistantMessage, String> {
        Ok(AssistantMessage {
            content: self.content.to_event()?,
            origin: self.origin.to_event()?,
            stop: self.stop.to_event()?,
            ..AssistantMessage::default()
        })
    }
}

/// A tool result without its call's time and failure kind, which its caller sets.
impl ToEvent for RigToolResult {
    type Output = ToolResult;
    fn to_event(&self) -> Result<ToolResult, String> {
        Ok(ToolResult {
            call: CallId::from(self.call.wire().into_owned()),
            name: self.name.to_string(),
            content: self.content.to_event()?,
            is_error: self.is_error,
            ..ToolResult::default()
        })
    }
}

impl ToEvent for RigToolResultContent {
    type Output = ResultPart;
    fn to_event(&self) -> Result<ResultPart, String> {
        match self {
            Self::Text(text) => Ok(ResultPart::Text {
                text: text.text.clone(),
            }),
            Self::Json { value } => Ok(ResultPart::Json {
                value: value.clone(),
            }),
            Self::Image(_) => Err(unkept("image content")),
        }
    }
}

impl ToEvent for RigAssistantContent {
    type Output = AssistantPart;
    fn to_event(&self) -> Result<AssistantPart, String> {
        Ok(match self {
            Self::Text(text) => AssistantPart::Text(TextPart {
                text: text.text.clone(),
                citations: text.citations().to_event()?,
                native: text.native.to_event()?,
            }),
            Self::Reasoning(reasoning) => AssistantPart::Reasoning(ReasoningPart {
                text: reasoning.text.clone(),
                redacted: reasoning.redacted,
                native: reasoning.native.to_event()?,
            }),
            Self::ToolCall(call) => AssistantPart::ToolCall(ToolCallPart {
                id: CallId::from(call.id.wire().into_owned()),
                local_id: call.id.is_local(),
                name: call.function.name.to_string(),
                arguments: call.function.arguments.clone(),
                invalid_arguments: call.function.invalid_arguments.clone(),
                native: call.native.to_event()?,
            }),
            Self::Opaque(opaque) => AssistantPart::Opaque(OpaquePart {
                item: opaque.item.clone(),
                replay: opaque.replay,
            }),
            Self::Image(_) => return Err(unkept("image content")),
            other => return Err(unkept(format_args!("content {other:?}"))),
        })
    }
}

impl ToEvent for RigNative {
    type Output = Native;
    fn to_event(&self) -> Result<Native, String> {
        let Self {
            item,
            fingerprint,
            baseline,
            edited,
            blob_slot,
        } = self;
        Ok(Native {
            item: item.clone(),
            fingerprint: fingerprint.to_event()?,
            baseline: baseline.clone(),
            edited: *edited,
            blob_slot: blob_slot.as_deref().map(str::to_owned),
        })
    }
}

/// Rig gives a fingerprint no accessor: its serde form is its hex.
impl ToEvent for RigFingerprint {
    type Output = Fingerprint;
    fn to_event(&self) -> Result<Fingerprint, String> {
        let Ok(Value::String(hex)) = serde_json::to_value(self) else {
            unreachable!("a fingerprint serializes as a string");
        };
        Ok(Fingerprint::from(hex))
    }
}

impl ToEvent for RigOrigin {
    type Output = Origin;
    fn to_event(&self) -> Result<Origin, String> {
        Ok(Origin {
            api: self.api.as_str().to_owned(),
            provider: self.provider.clone(),
            model: self.model.clone(),
            response_model: self.response_model.clone(),
            response_id: self.response_id.clone(),
            context: self.context.to_event()?,
        })
    }
}

impl ToEvent for RigStopReason {
    type Output = Stop;
    fn to_event(&self) -> Result<Stop, String> {
        Ok(match self {
            Self::Stop => Stop::Stop,
            Self::Length => Stop::Length,
            Self::ToolUse => Stop::ToolUse,
            Self::Error(text) => Stop::Error(text.clone()),
            Self::Aborted(text) => Stop::Aborted(text.clone()),
            other => return Err(unkept(format_args!("stop reason {other:?}"))),
        })
    }
}

/// The usage worth keeping: `None` when the provider reported nothing.
impl ToEvent for RigUsage {
    type Output = Option<Usage>;
    fn to_event(&self) -> Result<Option<Usage>, String> {
        let kept = Usage {
            input: self.input_tokens,
            output: self.output_tokens,
            cached_input: self.cached_input_tokens,
            cache_creation_input: self.cache_creation_input_tokens,
            reasoning: self.reasoning_tokens,
            cost: self.cost.to_event()?,
        };
        Ok((kept != Usage::default()).then_some(kept))
    }
}

impl ToEvent for RigCost {
    type Output = Cost;
    fn to_event(&self) -> Result<Cost, String> {
        Ok(Cost {
            total: self.total,
            input: self.input,
            output: self.output,
            cache_read: self.cache_read,
            cache_write: self.cache_write,
            incomplete: !self.is_complete(),
        })
    }
}

impl ToEvent for RigCitation {
    type Output = Citation;
    fn to_event(&self) -> Result<Citation, String> {
        Ok(Citation {
            span: self.span.map(|span| Span {
                start: span.start() as u64,
                end: span.end() as u64,
            }),
            sources: self.sources.to_event()?,
        })
    }
}

impl ToEvent for RigSource {
    type Output = Source;
    fn to_event(&self) -> Result<Source, String> {
        let location = match &self.location {
            RigSourceLocation::Document { index, id, within } => Location::Document {
                index: *index,
                id: id.clone(),
                within: within.to_event()?,
            },
            RigSourceLocation::Url { url } => Location::Url { url: url.clone() },
            RigSourceLocation::File {
                file_id,
                filename,
                container_id,
            } => Location::File {
                file_id: file_id.clone(),
                filename: filename.clone(),
                container_id: container_id.clone(),
            },
            RigSourceLocation::SearchResult {
                index,
                source,
                blocks,
            } => Location::SearchResult {
                index: *index,
                source: source.clone(),
                blocks: blocks.as_ref().map(|b| Span {
                    start: b.start.into(),
                    end: b.end.into(),
                }),
            },
            RigSourceLocation::ToolOutput { id } => Location::ToolOutput { id: id.clone() },
            other => return Err(unkept(format_args!("source {other:?}"))),
        };
        Ok(Source {
            location,
            title: self.title.clone(),
            cited_text: self.cited_text.clone(),
            confidence: self.confidence,
        })
    }
}

impl ToEvent for RigDocumentRange {
    type Output = Within;
    fn to_event(&self) -> Result<Within, String> {
        Ok(match self {
            Self::Chars(r) => Within {
                unit: Unit::Chars,
                start: r.start,
                end: r.end,
            },
            Self::Pages(r) => Within {
                unit: Unit::Pages,
                start: r.start.into(),
                end: r.end.into(),
            },
            Self::Blocks(r) => Within {
                unit: Unit::Blocks,
                start: r.start.into(),
                end: r.end.into(),
            },
            other => return Err(unkept(format_args!("document range {other:?}"))),
        })
    }
}

fn unkept(what: impl std::fmt::Display) -> String {
    format!("keelrs does not keep {what}")
}
