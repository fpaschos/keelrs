//! keelrs → Rig: every [`ToRig`] impl.

use std::sync::Arc;

use rig_core::completion::{
    Effort as RigEffort, Reasoning as RigReasoningLevel, ToolDefinition as RigToolDefinition,
};
use rig_core::message::{
    Api as RigApi, AssistantContent as RigAssistantContent,
    AssistantMessage as RigAssistantMessage, CallId as RigCallId, Citation as RigCitation,
    DocumentRange as RigDocumentRange, Fingerprint as RigFingerprint, Message as RigMessage,
    Native as RigNative, Opaque as RigOpaque, Origin as RigOrigin,
    ProviderCallId as RigProviderCallId, Reasoning as RigReasoning, Source as RigSource,
    SourceLocation as RigSourceLocation, StopReason as RigStopReason, Text as RigText,
    ToolCall as RigToolCall, ToolFunction as RigToolFunction, ToolName as RigToolName,
    ToolResult as RigToolResult, ToolResultContent as RigToolResultContent,
    UserContent as RigUserContent,
};
// Rig's answer to a tool call; `RigToolResult` is the message part that carries it.
use rig_core::tool::{
    ToolErrorKind as RigToolErrorKind, ToolExecutionError as RigToolExecutionError,
    ToolOutput as RigToolOutput, ToolResult as RigToolOutcome,
};
use serde_json::Value;

use super::ToRig;
use crate::Tool;
use crate::event::{
    AssistantMessage, AssistantPart, CallId, Citation, Fingerprint, Location, Native, Origin,
    ResultPart, Source, Stop, ToolResult, Unit, UserPart, Within,
};
use crate::model::Thinking;
use crate::tool::{Called, FailKind};

/// Rig's user message for `content`.
pub(in crate::agent::rig) fn user_to_rig(content: &[UserPart]) -> RigMessage {
    RigMessage::User {
        content: content
            .iter()
            .map(|UserPart::Text { text }| RigUserContent::Text(RigText::new(text.clone())))
            .collect(),
    }
}

/// Rig's result for `result`, answering the call `id`: only the call it
/// answers tells a Rig-issued id from a provider's.
pub(in crate::agent::rig) fn tool_result_to_rig(
    result: &ToolResult,
    id: RigCallId,
) -> Result<RigToolResult, String> {
    Ok(RigToolResult {
        call: id,
        name: tool_name_to_rig(&result.name)?,
        content: result.content.to_rig()?,
        is_error: result.is_error,
    })
}

/// A tool's name, which Rig checks.
pub(in crate::agent::rig) fn tool_name_to_rig(name: &str) -> Result<RigToolName, String> {
    RigToolName::new(name).map_err(|e| e.to_string())
}

/// Rig's citation of `text`; its span must fall on `text`'s character boundaries.
fn citation_to_rig(citation: &Citation, text: &RigText) -> Result<RigCitation, String> {
    let mut rig = RigCitation::new(citation.sources.to_rig()?);
    rig.span = citation
        .span
        .map(|span| {
            let range = fit(span.start)?..fit(span.end)?;
            text.span(range)
                .ok_or_else(|| format!("citation span {span:?} does not fit its text"))
        })
        .transpose()?;
    Ok(rig)
}

impl ToRig for AssistantMessage {
    type Output = RigAssistantMessage;
    fn to_rig(&self) -> Result<RigAssistantMessage, String> {
        let mut rig = RigAssistantMessage::new(self.content.to_rig()?);
        rig.origin = self.origin.to_rig()?;
        rig.stop = self.stop.to_rig()?;
        Ok(rig)
    }
}

impl ToRig for AssistantPart {
    type Output = RigAssistantContent;
    fn to_rig(&self) -> Result<RigAssistantContent, String> {
        Ok(match self {
            Self::Text(part) => {
                let text = RigText::new(part.text.clone());
                let citations = part
                    .citations
                    .iter()
                    .map(|c| citation_to_rig(c, &text))
                    .collect::<Result<Vec<_>, _>>()?;
                let mut text = text.with_citations(citations);
                text.native = part.native.to_rig()?;
                RigAssistantContent::Text(text)
            }
            Self::Reasoning(part) => {
                let mut reasoning = RigReasoning::new(part.text.clone());
                reasoning.redacted = part.redacted;
                reasoning.native = part.native.to_rig()?;
                RigAssistantContent::Reasoning(reasoning)
            }
            Self::ToolCall(part) => {
                let mut function = RigToolFunction::new(
                    tool_name_to_rig(&part.name)?,
                    Value::Object(part.arguments.clone()),
                );
                function
                    .invalid_arguments
                    .clone_from(&part.invalid_arguments);
                let id = if part.local_id {
                    rig_issued(&part.id)?
                } else {
                    RigProviderCallId::new(part.id.to_string())
                        .map(RigCallId::Provider)
                        .ok_or_else(|| "a tool call has an empty id".to_owned())?
                };
                let mut call = RigToolCall::new(id, function);
                call.native = part.native.to_rig()?;
                RigAssistantContent::ToolCall(call)
            }
            Self::Opaque(part) => RigAssistantContent::Opaque(RigOpaque {
                item: part.item.clone(),
                replay: part.replay,
            }),
        })
    }
}

/// A call id Rig issued: Rig gives no constructor from its UUID, only serde.
fn rig_issued(id: &CallId) -> Result<RigCallId, String> {
    serde_json::from_value(Value::String(id.to_string()))
        .map(RigCallId::Local)
        .map_err(|e| format!("call id `{id}`: {e}"))
}

impl ToRig for ResultPart {
    type Output = RigToolResultContent;
    fn to_rig(&self) -> Result<RigToolResultContent, String> {
        Ok(match self {
            Self::Text { text } => RigToolResultContent::text(text.clone()),
            Self::Json { value } => RigToolResultContent::Json {
                value: value.clone(),
            },
        })
    }
}

impl ToRig for Native {
    type Output = RigNative;
    fn to_rig(&self) -> Result<RigNative, String> {
        Ok(RigNative {
            item: self.item.clone(),
            fingerprint: self.fingerprint.to_rig()?,
        })
    }
}

/// Rig gives a fingerprint no constructor from its hex, only serde.
impl ToRig for Fingerprint {
    type Output = RigFingerprint;
    fn to_rig(&self) -> Result<RigFingerprint, String> {
        serde_json::from_value(Value::String(self.to_string()))
            .map_err(|e| format!("fingerprint `{self}`: {e}"))
    }
}

impl ToRig for Origin {
    type Output = RigOrigin;
    fn to_rig(&self) -> Result<RigOrigin, String> {
        let mut rig = RigOrigin::new(
            RigApi::from(self.api.clone()),
            self.provider.clone(),
            self.model.clone(),
        );
        rig.response_model.clone_from(&self.response_model);
        rig.response_id.clone_from(&self.response_id);
        rig.context = self.context.to_rig()?;
        Ok(rig)
    }
}

impl ToRig for Stop {
    type Output = RigStopReason;
    fn to_rig(&self) -> Result<RigStopReason, String> {
        Ok(match self {
            Self::Stop => RigStopReason::Stop,
            Self::Length => RigStopReason::Length,
            Self::ToolUse => RigStopReason::ToolUse,
            Self::Error(text) => RigStopReason::Error(text.clone()),
            Self::Aborted(text) => RigStopReason::Aborted(text.clone()),
        })
    }
}

impl ToRig for Source {
    type Output = RigSource;
    fn to_rig(&self) -> Result<RigSource, String> {
        let location = match &self.location {
            Location::Document { index, id, within } => RigSourceLocation::Document {
                index: *index,
                id: id.clone(),
                within: within.to_rig()?,
            },
            Location::Url { url } => RigSourceLocation::Url { url: url.clone() },
            Location::File {
                file_id,
                filename,
                container_id,
            } => RigSourceLocation::File {
                file_id: file_id.clone(),
                filename: filename.clone(),
                container_id: container_id.clone(),
            },
            Location::SearchResult {
                index,
                source,
                blocks,
            } => RigSourceLocation::SearchResult {
                index: *index,
                source: source.clone(),
                blocks: blocks
                    .map(|b| Ok::<_, String>(fit(b.start)?..fit(b.end)?))
                    .transpose()?,
            },
            Location::ToolOutput { id } => RigSourceLocation::ToolOutput { id: id.clone() },
        };
        let mut rig = RigSource::new(location);
        rig.title.clone_from(&self.title);
        rig.cited_text.clone_from(&self.cited_text);
        rig.confidence = self.confidence;
        Ok(rig)
    }
}

impl ToRig for Within {
    type Output = RigDocumentRange;
    fn to_rig(&self) -> Result<RigDocumentRange, String> {
        Ok(match self.unit {
            Unit::Chars => RigDocumentRange::Chars(self.start..self.end),
            Unit::Pages => RigDocumentRange::Pages(fit(self.start)?..fit(self.end)?),
            Unit::Blocks => RigDocumentRange::Blocks(fit(self.start)?..fit(self.end)?),
        })
    }
}

/// What the model is sent for a tool.
impl ToRig for Tool {
    type Output = Arc<RigToolDefinition>;
    fn to_rig(&self) -> Result<Arc<RigToolDefinition>, String> {
        Ok(Arc::new(RigToolDefinition::new(
            tool_name_to_rig(&self.name)?,
            &*self.description,
            (*self.schema).clone(),
        )))
    }
}

/// What Rig is answered with for a call: a string is text, `()` empty
/// text, any other value JSON, and a failure keeps its kind.
impl ToRig for Called {
    type Output = RigToolOutcome;
    fn to_rig(&self) -> Result<RigToolOutcome, String> {
        Ok(match self {
            Ok(Value::String(text)) => RigToolOutcome::success(RigToolOutput::text(text.clone())),
            Ok(Value::Null) => RigToolOutcome::success(RigToolOutput::text("")),
            Ok(value) => RigToolOutcome::success(RigToolOutput::json(value.clone())),
            Err(failed) => RigToolOutcome::failed(RigToolExecutionError::new(
                failed.kind.to_rig()?,
                failed.message.clone(),
            )),
        })
    }
}

impl ToRig for FailKind {
    type Output = RigToolErrorKind;
    fn to_rig(&self) -> Result<RigToolErrorKind, String> {
        Ok(match self {
            Self::InvalidArgs => RigToolErrorKind::InvalidArgs,
            Self::NotFound => RigToolErrorKind::NotFound,
            Self::PermissionDenied => RigToolErrorKind::PermissionDenied,
            Self::Timeout => RigToolErrorKind::Timeout,
            Self::Other => RigToolErrorKind::Other,
        })
    }
}

/// keelrs's thinking level, 1:1 onto Rig's.
impl ToRig for Thinking {
    type Output = RigReasoningLevel;
    fn to_rig(&self) -> Result<RigReasoningLevel, String> {
        Ok(match self {
            Self::Off => RigReasoningLevel::Off,
            Self::Minimal => RigEffort::Minimal.into(),
            Self::Low => RigEffort::Low.into(),
            Self::Medium => RigEffort::Medium.into(),
            Self::High => RigEffort::High.into(),
            Self::XHigh => RigEffort::XHigh.into(),
            Self::Max => RigEffort::Max.into(),
        })
    }
}

/// `n` as Rig's narrower type.
fn fit<T: TryFrom<u64>>(n: u64) -> Result<T, String> {
    T::try_from(n).map_err(|_| format!("{n} is out of range"))
}
