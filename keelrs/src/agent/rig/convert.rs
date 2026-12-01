//! The one converter between Rig's messages and keelrs's events, both ways.
//!
//! Rig to event fails on content keelrs does not keep (image, audio, video,
//! document); event to Rig fails on a stored value Rig refuses, such as a
//! fingerprint that is not 16 hex digits.

use std::time::Duration;

use rig_core::completion::{Cost as RigCost, Usage as RigUsage};
use rig_core::message::{
    Api, AssistantContent, AssistantMessage as RigAssistantMessage, CallId as RigCallId,
    Citation as RigCitation, DocumentRange, Fingerprint as RigFingerprint, Message as RigMessage,
    Native as RigNative, Opaque, Origin as RigOrigin, ProviderCallId, Reasoning,
    Source as RigSource, SourceLocation, StopReason, Text, ToolCall, ToolFunction, ToolName,
    ToolResult as RigToolResult, ToolResultContent, UserContent,
};
use serde_json::Value;

use crate::event::{
    AssistantMessage, AssistantPart, CallId, Citation, Cost, Event, Fingerprint, Location, Native,
    OpaquePart, Origin, ReasoningPart, ResultPart, Source, Span, Stop, TextPart, ToolCallPart,
    ToolResult, Unit, Usage, UserPart, Within,
};
use crate::tool::FailKind;

/// The event for one model answer, with the usage and time of its call.
pub(super) fn assistant(
    message: &RigAssistantMessage,
    usage: &RigUsage,
    elapsed: Duration,
) -> Result<AssistantMessage, String> {
    Ok(AssistantMessage {
        content: message
            .content
            .iter()
            .map(assistant_part)
            .collect::<Result<_, _>>()?,
        origin: message.origin.as_ref().map(origin),
        stop: message.stop.as_ref().map(stop).transpose()?,
        usage: self::usage(usage),
        elapsed_ms: millis(elapsed),
    })
}

/// The events for a user message Rig committed: its tool results, closed by
/// `ToolResultsCommitted`, then its text as a `UserMessage`.
pub(super) fn user(content: &[UserContent]) -> Result<Vec<Event>, String> {
    let mut results = Vec::new();
    let mut text = Vec::new();
    for item in content {
        match item {
            UserContent::Text(part) => text.push(UserPart::Text {
                text: part.text.clone(),
            }),
            UserContent::ToolResult(result) => {
                results.push(Event::ToolResult(tool_result(
                    result,
                    Duration::ZERO,
                    None,
                )?));
            }
            UserContent::Image(_) => return Err(unkept("image content")),
            UserContent::Audio(_) => return Err(unkept("audio content")),
            UserContent::Video(_) => return Err(unkept("video content")),
            UserContent::Document(_) => return Err(unkept("document content")),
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

/// The event for one tool call's result, how long it ran, and why it failed.
pub(super) fn tool_result(
    result: &RigToolResult,
    elapsed: Duration,
    failure: Option<FailKind>,
) -> Result<ToolResult, String> {
    let content = result
        .content
        .iter()
        .map(|part| match part {
            ToolResultContent::Text(text) => Ok(ResultPart::Text {
                text: text.text.clone(),
            }),
            ToolResultContent::Json { value } => Ok(ResultPart::Json {
                value: value.clone(),
            }),
            ToolResultContent::Image(_) => Err(unkept("image content")),
        })
        .collect::<Result<_, _>>()?;
    Ok(ToolResult {
        call: CallId::from(result.call.wire().into_owned()),
        name: result.name.to_string(),
        content,
        is_error: result.is_error,
        elapsed_ms: millis(elapsed),
        failure,
    })
}

/// Rig's user message for `content`.
pub(super) fn to_user(content: &[UserPart]) -> RigMessage {
    RigMessage::User {
        content: content
            .iter()
            .map(|UserPart::Text { text }| UserContent::Text(Text::new(text.clone())))
            .collect(),
    }
}

/// Rig's assistant message for `message`.
pub(super) fn to_assistant(message: &AssistantMessage) -> Result<RigAssistantMessage, String> {
    let content = message
        .content
        .iter()
        .map(to_assistant_part)
        .collect::<Result<_, _>>()?;
    let mut rig = RigAssistantMessage::new(content);
    rig.origin = message.origin.as_ref().map(to_origin).transpose()?;
    rig.stop = message.stop.as_ref().map(to_stop);
    Ok(rig)
}

/// Rig's result for `result`, answering the call `id`.
pub(super) fn to_tool_result(result: &ToolResult, id: RigCallId) -> Result<RigToolResult, String> {
    Ok(RigToolResult {
        call: id,
        name: tool_name(&result.name)?,
        content: result
            .content
            .iter()
            .map(|part| match part {
                ResultPart::Text { text } => ToolResultContent::text(text.clone()),
                ResultPart::Json { value } => ToolResultContent::Json {
                    value: value.clone(),
                },
            })
            .collect(),
        is_error: result.is_error,
    })
}

/// A call id as stored: the provider's, or the UUID Rig issued.
fn to_call_id(id: &CallId, local: bool) -> Result<RigCallId, String> {
    let wire = id.to_string();
    if local {
        return serde_json::from_value(Value::String(wire.clone()))
            .map(RigCallId::Local)
            .map_err(|e| format!("call id `{wire}`: {e}"));
    }
    ProviderCallId::new(wire)
        .map(RigCallId::Provider)
        .ok_or_else(|| "a tool call has an empty id".to_owned())
}

fn assistant_part(content: &AssistantContent) -> Result<AssistantPart, String> {
    Ok(match content {
        AssistantContent::Text(text) => AssistantPart::Text(TextPart {
            text: text.text.clone(),
            citations: text
                .citations()
                .iter()
                .map(citation)
                .collect::<Result<_, _>>()?,
            native: text.native.as_ref().map(native),
        }),
        AssistantContent::Reasoning(reasoning) => AssistantPart::Reasoning(ReasoningPart {
            text: reasoning.text.clone(),
            redacted: reasoning.redacted,
            native: reasoning.native.as_ref().map(native),
        }),
        AssistantContent::ToolCall(call) => AssistantPart::ToolCall(ToolCallPart {
            id: CallId::from(call.id.wire().into_owned()),
            local_id: call.id.is_local(),
            name: call.function.name.to_string(),
            arguments: call.function.arguments.clone(),
            invalid_arguments: call.function.invalid_arguments.clone(),
            native: call.native.as_ref().map(native),
        }),
        AssistantContent::Opaque(opaque) => AssistantPart::Opaque(OpaquePart {
            item: opaque.item.clone(),
            replay: opaque.replay,
        }),
        AssistantContent::Image(_) => return Err(unkept("image content")),
        other => return Err(unkept(format_args!("content {other:?}"))),
    })
}

fn to_assistant_part(part: &AssistantPart) -> Result<AssistantContent, String> {
    Ok(match part {
        AssistantPart::Text(part) => {
            let text = Text::new(part.text.clone());
            let citations = part
                .citations
                .iter()
                .map(|c| to_citation(&text, c))
                .collect::<Result<Vec<_>, _>>()?;
            let mut text = text.with_citations(citations);
            text.native = part.native.as_ref().map(to_native).transpose()?;
            AssistantContent::Text(text)
        }
        AssistantPart::Reasoning(part) => {
            let mut reasoning = Reasoning::new(part.text.clone());
            reasoning.redacted = part.redacted;
            reasoning.native = part.native.as_ref().map(to_native).transpose()?;
            AssistantContent::Reasoning(reasoning)
        }
        AssistantPart::ToolCall(part) => {
            let mut function = ToolFunction::new(
                tool_name(&part.name)?,
                Value::Object(part.arguments.clone()),
            );
            function
                .invalid_arguments
                .clone_from(&part.invalid_arguments);
            let mut call = ToolCall::new(to_call_id(&part.id, part.local_id)?, function);
            call.native = part.native.as_ref().map(to_native).transpose()?;
            AssistantContent::ToolCall(call)
        }
        AssistantPart::Opaque(part) => AssistantContent::Opaque(Opaque {
            item: part.item.clone(),
            replay: part.replay,
        }),
    })
}

fn native(native: &RigNative) -> Native {
    Native {
        item: native.item.clone(),
        fingerprint: fingerprint(native.fingerprint),
    }
}

fn to_native(native: &Native) -> Result<RigNative, String> {
    Ok(RigNative {
        item: native.item.clone(),
        fingerprint: to_fingerprint(&native.fingerprint)?,
    })
}

fn fingerprint(fingerprint: RigFingerprint) -> Fingerprint {
    let Ok(Value::String(hex)) = serde_json::to_value(fingerprint) else {
        unreachable!("a fingerprint serializes as a string");
    };
    Fingerprint::from(hex)
}

fn to_fingerprint(fingerprint: &Fingerprint) -> Result<RigFingerprint, String> {
    serde_json::from_value(Value::String(fingerprint.to_string()))
        .map_err(|e| format!("fingerprint `{fingerprint}`: {e}"))
}

fn origin(origin: &RigOrigin) -> Origin {
    Origin {
        api: origin.api.as_str().to_owned(),
        provider: origin.provider.clone(),
        model: origin.model.clone(),
        response_model: origin.response_model.clone(),
        response_id: origin.response_id.clone(),
        context: origin.context.map(fingerprint),
    }
}

fn to_origin(origin: &Origin) -> Result<RigOrigin, String> {
    let mut rig = RigOrigin::new(
        Api::from(origin.api.clone()),
        origin.provider.clone(),
        origin.model.clone(),
    );
    rig.response_model.clone_from(&origin.response_model);
    rig.response_id.clone_from(&origin.response_id);
    rig.context = origin.context.as_ref().map(to_fingerprint).transpose()?;
    Ok(rig)
}

fn stop(stop: &StopReason) -> Result<Stop, String> {
    Ok(match stop {
        StopReason::Stop => Stop::Stop,
        StopReason::Length => Stop::Length,
        StopReason::ToolUse => Stop::ToolUse,
        StopReason::Error(text) => Stop::Error(text.clone()),
        StopReason::Aborted(text) => Stop::Aborted(text.clone()),
        other => return Err(unkept(format_args!("stop reason {other:?}"))),
    })
}

fn to_stop(stop: &Stop) -> StopReason {
    match stop {
        Stop::Stop => StopReason::Stop,
        Stop::Length => StopReason::Length,
        Stop::ToolUse => StopReason::ToolUse,
        Stop::Error(text) => StopReason::Error(text.clone()),
        Stop::Aborted(text) => StopReason::Aborted(text.clone()),
    }
}

/// The usage worth keeping: `None` when the provider reported nothing.
fn usage(usage: &RigUsage) -> Option<Usage> {
    let kept = Usage {
        input: usage.input_tokens,
        output: usage.output_tokens,
        cached_input: usage.cached_input_tokens,
        cache_creation_input: usage.cache_creation_input_tokens,
        reasoning: usage.reasoning_tokens,
        cost: usage.cost.as_ref().map(cost),
    };
    (kept != Usage::default()).then_some(kept)
}

fn cost(cost: &RigCost) -> Cost {
    Cost {
        total: cost.total,
        input: cost.input,
        output: cost.output,
        cache_read: cost.cache_read,
        cache_write: cost.cache_write,
        incomplete: !cost.is_complete(),
    }
}

fn citation(citation: &RigCitation) -> Result<Citation, String> {
    Ok(Citation {
        span: citation.span.map(|span| Span {
            start: span.start() as u64,
            end: span.end() as u64,
        }),
        sources: citation
            .sources
            .iter()
            .map(source)
            .collect::<Result<_, _>>()?,
    })
}

/// Rig's citation of `text`; its span must fall on `text`'s character boundaries.
fn to_citation(text: &Text, citation: &Citation) -> Result<RigCitation, String> {
    let sources = citation
        .sources
        .iter()
        .map(to_source)
        .collect::<Result<Vec<_>, _>>()?;
    let mut rig = RigCitation::new(sources);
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

fn source(source: &RigSource) -> Result<Source, String> {
    let location = match &source.location {
        SourceLocation::Document { index, id, within } => Location::Document {
            index: *index,
            id: id.clone(),
            within: within.as_ref().map(self::within).transpose()?,
        },
        SourceLocation::Url { url } => Location::Url { url: url.clone() },
        SourceLocation::File {
            file_id,
            filename,
            container_id,
        } => Location::File {
            file_id: file_id.clone(),
            filename: filename.clone(),
            container_id: container_id.clone(),
        },
        SourceLocation::SearchResult {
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
        SourceLocation::ToolOutput { id } => Location::ToolOutput { id: id.clone() },
        other => return Err(unkept(format_args!("source {other:?}"))),
    };
    Ok(Source {
        location,
        title: source.title.clone(),
        cited_text: source.cited_text.clone(),
        confidence: source.confidence,
    })
}

fn to_source(source: &Source) -> Result<RigSource, String> {
    let location = match &source.location {
        Location::Document { index, id, within } => SourceLocation::Document {
            index: *index,
            id: id.clone(),
            within: within.as_ref().map(to_within).transpose()?,
        },
        Location::Url { url } => SourceLocation::Url { url: url.clone() },
        Location::File {
            file_id,
            filename,
            container_id,
        } => SourceLocation::File {
            file_id: file_id.clone(),
            filename: filename.clone(),
            container_id: container_id.clone(),
        },
        Location::SearchResult {
            index,
            source,
            blocks,
        } => SourceLocation::SearchResult {
            index: *index,
            source: source.clone(),
            blocks: blocks
                .map(|b| Ok::<_, String>(fit(b.start)?..fit(b.end)?))
                .transpose()?,
        },
        Location::ToolOutput { id } => SourceLocation::ToolOutput { id: id.clone() },
    };
    let mut rig = RigSource::new(location);
    rig.title.clone_from(&source.title);
    rig.cited_text.clone_from(&source.cited_text);
    rig.confidence = source.confidence;
    Ok(rig)
}

fn within(range: &DocumentRange) -> Result<Within, String> {
    Ok(match range {
        DocumentRange::Chars(r) => Within {
            unit: Unit::Chars,
            start: r.start,
            end: r.end,
        },
        DocumentRange::Pages(r) => Within {
            unit: Unit::Pages,
            start: r.start.into(),
            end: r.end.into(),
        },
        DocumentRange::Blocks(r) => Within {
            unit: Unit::Blocks,
            start: r.start.into(),
            end: r.end.into(),
        },
        other => return Err(unkept(format_args!("document range {other:?}"))),
    })
}

fn to_within(within: &Within) -> Result<DocumentRange, String> {
    Ok(match within.unit {
        Unit::Chars => DocumentRange::Chars(within.start..within.end),
        Unit::Pages => DocumentRange::Pages(fit(within.start)?..fit(within.end)?),
        Unit::Blocks => DocumentRange::Blocks(fit(within.start)?..fit(within.end)?),
    })
}

fn tool_name(name: &str) -> Result<ToolName, String> {
    ToolName::new(name).map_err(|e| e.to_string())
}

/// `n` as Rig's narrower type.
fn fit<T: TryFrom<u64>>(n: u64) -> Result<T, String> {
    T::try_from(n).map_err(|_| format!("{n} is out of range"))
}

/// Whole milliseconds, saturating at `u64::MAX`.
fn millis(elapsed: Duration) -> u64 {
    u64::try_from(elapsed.as_millis()).unwrap_or(u64::MAX)
}

fn unkept(what: impl std::fmt::Display) -> String {
    format!("keelrs does not keep {what}")
}
