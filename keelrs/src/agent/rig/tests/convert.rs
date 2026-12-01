//! The converter between Rig's messages and keelrs's events: what no public
//! seam reaches, since the scripted model sends no reasoning, citations,
//! provider items or usage.

use rig_core::completion::{
    AssistantContent as RigAssistantContent, Cost as RigCost, Usage as RigUsage,
};
use rig_core::message::{
    AssistantMessage as RigAssistantMessage, Citation as RigCitation,
    DocumentRange as RigDocumentRange, Fingerprint as RigFingerprint, Image as RigImage,
    Native as RigNative, Opaque as RigOpaque, Origin as RigOrigin, Reasoning as RigReasoning,
    Source as RigSource, SourceLocation as RigSourceLocation, StopReason as RigStopReason,
    Text as RigText, ToolCall as RigToolCall, ToolFunction as RigToolFunction,
    ToolName as RigToolName, UserContent as RigUserContent,
};
use serde_json::json;

use super::super::convert::{ToEvent as _, ToRig as _, user_to_events};
use crate::event::AssistantMessage;

/// `content` with its provider item, fingerprinted as Rig does at decode time.
fn with_native(content: RigAssistantContent, item: serde_json::Value) -> RigAssistantContent {
    with_native_as(content, item, |_| {})
}

/// [`with_native`], with the provider item then changed by `edit`.
fn with_native_as(
    content: RigAssistantContent,
    item: serde_json::Value,
    edit: impl FnOnce(&mut RigNative),
) -> RigAssistantContent {
    let mut native = RigNative {
        item,
        fingerprint: content.fingerprint(),
        baseline: None,
        edited: false,
        blob_slot: None,
    };
    edit(&mut native);
    let native = Some(native);
    match content {
        RigAssistantContent::Text(mut text) => {
            text.native = native;
            RigAssistantContent::Text(text)
        }
        RigAssistantContent::Reasoning(mut reasoning) => {
            reasoning.native = native;
            RigAssistantContent::Reasoning(reasoning)
        }
        RigAssistantContent::ToolCall(mut call) => {
            call.native = native;
            RigAssistantContent::ToolCall(call)
        }
        other => other,
    }
}

/// A text citing every kind of source, one span of it and the whole.
fn cited() -> RigText {
    let text = RigText::new("Dock Seven is open.");
    let mut spanned = RigCitation::new([
        RigSource::new(RigSourceLocation::Url {
            url: "https://example.com/docks".to_owned(),
        })
        .title("Docks")
        .cited_text("Dock Seven")
        .confidence(0.5),
        RigSource::new(RigSourceLocation::Document {
            index: Some(0),
            id: Some("doc-1".to_owned()),
            within: Some(RigDocumentRange::Pages(2..3)),
        }),
        RigSource::new(RigSourceLocation::Document {
            index: None,
            id: None,
            within: Some(RigDocumentRange::Chars(0..10)),
        }),
    ]);
    spanned.span = Some(text.span(0..10).expect("on a character boundary"));
    let whole = RigCitation::new([
        RigSource::new(RigSourceLocation::File {
            file_id: "file-1".to_owned(),
            filename: Some("docks.md".to_owned()),
            container_id: None,
        }),
        RigSource::new(RigSourceLocation::SearchResult {
            index: 1,
            source: "search".to_owned(),
            blocks: Some(0..2),
        }),
        RigSource::new(RigSourceLocation::ToolOutput {
            id: "c0".to_owned(),
        }),
    ]);
    text.with_citations([spanned, whole])
}

/// An answer with every kind of block, a full origin, and `stop`.
fn answer(stop: RigStopReason) -> RigAssistantMessage {
    let name = RigToolName::new("lookup_order").unwrap();
    let redacted = RigReasoning {
        redacted: true,
        ..RigReasoning::default()
    };
    let content = vec![
        with_native_as(
            RigAssistantContent::Reasoning(RigReasoning::new("I should look it up.")),
            json!({"type": "thinking", "signature": "c2ln"}),
            |native| native.blob_slot = Some("/signature".into()),
        ),
        with_native(
            RigAssistantContent::Reasoning(redacted),
            json!({"type": "redacted_thinking", "data": "ZGF0YQ=="}),
        ),
        with_native(
            RigAssistantContent::Text(cited()),
            json!({"type": "text", "flag": false}),
        ),
        // The provider sent no id: Rig issued one. The call was edited after
        // it was decoded.
        with_native_as(
            RigAssistantContent::ToolCall(RigToolCall::from_wire(
                "",
                RigToolFunction::new(name.clone(), json!({"order_id": "A1"})),
            )),
            json!({"type": "tool_use"}),
            |native| {
                native.baseline = Some(json!({"order_id": "A0", "weight": 0.5}));
                native.edited = true;
            },
        ),
        RigAssistantContent::ToolCall(RigToolCall::from_wire(
            "c2",
            RigToolFunction::parse(name, "{\"order_id\":"),
        )),
        RigAssistantContent::Opaque(RigOpaque {
            item: json!({"type": "web_search_call", "status": "completed"}),
            replay: true,
        }),
    ];
    let mut origin = RigOrigin::new("anthropic.messages", "anthropic", "claude-opus-5-5");
    origin.response_model = Some("claude-opus-5-5-20261101".to_owned());
    origin.response_id = Some("msg_01".to_owned());
    origin.context = Some(RigFingerprint::of(&"tools and system prompt"));
    let mut message = RigAssistantMessage::new(content);
    message.origin = Some(origin);
    message.stop = Some(stop);
    message
}

#[test]
fn an_answer_comes_back_from_its_json_as_it_was() {
    for stop in [
        RigStopReason::Stop,
        RigStopReason::Length,
        RigStopReason::ToolUse,
        RigStopReason::Error("overloaded".to_owned()),
        RigStopReason::Aborted("cancelled".to_owned()),
    ] {
        let rig = answer(stop);
        let kept = rig.to_event().unwrap();
        let json = serde_json::to_string(&kept).unwrap();
        let read: AssistantMessage = serde_json::from_str(&json).unwrap();
        let back = read.to_rig().unwrap();

        // Equal blocks, provider items and their fingerprints included.
        assert_eq!(back, rig, "{json}");
    }
}

#[test]
fn a_provider_item_stored_before_baseline_edited_and_blob_slot_still_reads() {
    let fingerprint = RigFingerprint::of(&"Done.");
    let stored = json!({
        "content": [{
            "type": "text",
            "text": "Done.",
            "native": {"item": {"type": "text"}, "fingerprint": fingerprint},
        }],
        "elapsed_ms": 0,
    });

    let read: AssistantMessage = serde_json::from_value(stored).unwrap();
    let back = read.to_rig().unwrap();

    let RigAssistantContent::Text(text) = &back.content[0] else {
        panic!("a text block: {back:?}");
    };
    assert_eq!(
        text.native,
        Some(RigNative {
            item: json!({"type": "text"}),
            fingerprint,
            baseline: None,
            edited: false,
            blob_slot: None,
        })
    );
}

#[test]
fn an_image_is_not_kept() {
    let mut rig = RigAssistantMessage::new(vec![RigAssistantContent::Image(RigImage::default())]);
    rig.stop = Some(RigStopReason::Stop);
    let kept = rig.to_event();
    assert_eq!(kept, Err("keelrs does not keep image content".to_owned()));

    let kept = user_to_events(&[RigUserContent::Image(RigImage::default())]);
    assert_eq!(
        kept.map(|_| ()),
        Err("keelrs does not keep image content".to_owned())
    );
}

#[test]
fn a_usage_keeps_its_cost_and_an_answer_leaves_out_none() {
    let usage = RigUsage::new()
        .input_tokens(1200)
        .output_tokens(300)
        .total_tokens(1500)
        .cached_input_tokens(1000)
        .cache_creation_input_tokens(200)
        .reasoning_tokens(120)
        .cost(
            RigCost::from_total(0.0123)
                .input(0.002)
                .output(0.0075)
                .cache_read(0.0028),
        );

    assert_eq!(
        serde_json::to_value(usage.to_event().unwrap()).unwrap(),
        json!({
            "input": 1200, "output": 300, "cached_input": 1000, "cache_creation_input": 200, "reasoning": 120,
            "cost": {"total": 0.0123, "input": 0.002, "output": 0.0075, "cache_read": 0.0028}})
    );

    assert_eq!(RigUsage::default().to_event(), Ok(None));
    let rig = RigAssistantMessage::new(vec![RigAssistantContent::text("Done.")]);
    assert_eq!(
        serde_json::to_value(rig.to_event().unwrap()).unwrap(),
        json!({"content": [{"type": "text", "text": "Done."}], "elapsed_ms": 0})
    );
}
