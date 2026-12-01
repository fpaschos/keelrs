//! The converter between Rig's messages and keelrs's events: what no public
//! seam reaches, since the scripted model sends no reasoning, citations,
//! provider items or usage.

use std::time::Duration;

use rig_core::completion::{AssistantContent, Cost, Usage};
use rig_core::message::{
    AssistantMessage, Citation, DocumentRange, Fingerprint, Image, Native, Opaque, Origin,
    Reasoning, Source, SourceLocation, StopReason, Text, ToolCall, ToolFunction, ToolName,
    UserContent,
};
use serde_json::json;

use super::super::convert::{assistant, to_assistant, user};
use crate::event::AssistantMessage as Kept;

/// `content` with its provider item, fingerprinted as Rig does at decode time.
fn with_native(content: AssistantContent, item: serde_json::Value) -> AssistantContent {
    let native = Some(Native {
        item,
        fingerprint: content.fingerprint(),
    });
    match content {
        AssistantContent::Text(mut text) => {
            text.native = native;
            AssistantContent::Text(text)
        }
        AssistantContent::Reasoning(mut reasoning) => {
            reasoning.native = native;
            AssistantContent::Reasoning(reasoning)
        }
        AssistantContent::ToolCall(mut call) => {
            call.native = native;
            AssistantContent::ToolCall(call)
        }
        other => other,
    }
}

/// A text citing every kind of source, one span of it and the whole.
fn cited() -> Text {
    let text = Text::new("Dock Seven is open.");
    let mut spanned = Citation::new([
        Source::new(SourceLocation::Url {
            url: "https://example.com/docks".to_owned(),
        })
        .title("Docks")
        .cited_text("Dock Seven")
        .confidence(0.5),
        Source::new(SourceLocation::Document {
            index: Some(0),
            id: Some("doc-1".to_owned()),
            within: Some(DocumentRange::Pages(2..3)),
        }),
        Source::new(SourceLocation::Document {
            index: None,
            id: None,
            within: Some(DocumentRange::Chars(0..10)),
        }),
    ]);
    spanned.span = Some(text.span(0..10).expect("on a character boundary"));
    let whole = Citation::new([
        Source::new(SourceLocation::File {
            file_id: "file-1".to_owned(),
            filename: Some("docks.md".to_owned()),
            container_id: None,
        }),
        Source::new(SourceLocation::SearchResult {
            index: 1,
            source: "search".to_owned(),
            blocks: Some(0..2),
        }),
        Source::new(SourceLocation::ToolOutput {
            id: "c0".to_owned(),
        }),
    ]);
    text.with_citations([spanned, whole])
}

/// An answer with every kind of block, a full origin, and `stop`.
fn answer(stop: StopReason) -> AssistantMessage {
    let name = ToolName::new("lookup_order").unwrap();
    let redacted = Reasoning {
        redacted: true,
        ..Reasoning::default()
    };
    let content = vec![
        with_native(
            AssistantContent::Reasoning(Reasoning::new("I should look it up.")),
            json!({"type": "thinking", "signature": "c2ln"}),
        ),
        with_native(
            AssistantContent::Reasoning(redacted),
            json!({"type": "redacted_thinking", "data": "ZGF0YQ=="}),
        ),
        with_native(
            AssistantContent::Text(cited()),
            json!({"type": "text", "flag": false}),
        ),
        // The provider sent no id: Rig issued one.
        with_native(
            AssistantContent::ToolCall(ToolCall::from_wire(
                "",
                ToolFunction::new(name.clone(), json!({"order_id": "A1"})),
            )),
            json!({"type": "tool_use"}),
        ),
        AssistantContent::ToolCall(ToolCall::from_wire(
            "c2",
            ToolFunction::parse(name, "{\"order_id\":"),
        )),
        AssistantContent::Opaque(Opaque {
            item: json!({"type": "web_search_call", "status": "completed"}),
            replay: true,
        }),
    ];
    let mut origin = Origin::new("anthropic.messages", "anthropic", "claude-opus-5-5");
    origin.response_model = Some("claude-opus-5-5-20261101".to_owned());
    origin.response_id = Some("msg_01".to_owned());
    origin.context = Some(Fingerprint::of(&"tools and system prompt"));
    let mut message = AssistantMessage::new(content);
    message.origin = Some(origin);
    message.stop = Some(stop);
    message
}

#[test]
fn an_answer_comes_back_from_its_json_as_it_was() {
    for stop in [
        StopReason::Stop,
        StopReason::Length,
        StopReason::ToolUse,
        StopReason::Error("overloaded".to_owned()),
        StopReason::Aborted("cancelled".to_owned()),
    ] {
        let rig = answer(stop);
        let kept = assistant(&rig, &Usage::default(), Duration::ZERO).unwrap();
        let json = serde_json::to_string(&kept).unwrap();
        let read: Kept = serde_json::from_str(&json).unwrap();
        let back = to_assistant(&read).unwrap();

        // Equal blocks, provider items and their fingerprints included.
        assert_eq!(back, rig, "{json}");
    }
}

#[test]
fn an_image_is_not_kept() {
    let mut rig = AssistantMessage::new(vec![AssistantContent::Image(Image::default())]);
    rig.stop = Some(StopReason::Stop);
    let kept = assistant(&rig, &Usage::default(), Duration::ZERO);
    assert_eq!(kept, Err("keelrs does not keep image content".to_owned()));

    let kept = user(&[UserContent::Image(Image::default())]);
    assert_eq!(
        kept.map(|_| ()),
        Err("keelrs does not keep image content".to_owned())
    );
}

#[test]
fn an_answer_keeps_its_usage_and_cost_and_leaves_out_none() {
    let rig = AssistantMessage::new(vec![AssistantContent::text("Done.")]);
    let usage = Usage::new()
        .input_tokens(1200)
        .output_tokens(300)
        .total_tokens(1500)
        .cached_input_tokens(1000)
        .cache_creation_input_tokens(200)
        .reasoning_tokens(120)
        .cost(
            Cost::from_total(0.0123)
                .input(0.002)
                .output(0.0075)
                .cache_read(0.0028),
        );

    let kept = assistant(&rig, &usage, Duration::from_millis(4210)).unwrap();
    assert_eq!(
        serde_json::to_value(&kept).unwrap(),
        json!({
            "content": [{"type": "text", "text": "Done."}],
            "usage": {
                "input": 1200, "output": 300, "cached_input": 1000, "cache_creation_input": 200, "reasoning": 120,
                "cost": {"total": 0.0123, "input": 0.002, "output": 0.0075, "cache_read": 0.0028}},
            "elapsed_ms": 4210})
    );

    let kept = assistant(&rig, &Usage::default(), Duration::ZERO).unwrap();
    assert_eq!(
        serde_json::to_value(&kept).unwrap(),
        json!({"content": [{"type": "text", "text": "Done."}], "elapsed_ms": 0})
    );
}
