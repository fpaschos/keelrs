//! The thinking level that a model call asks for, and the warning when it is
//! not the declared one. `testing::Request` shows no level, and the log is
//! read on the test's own thread.

use std::io::{self, Read as _};

use rig_core::completion::{Effort as RigEffort, Reasoning as RigReasoning};
use rig_core::test_utils::MockTurn as RigMockTurn;

use super::*;
use crate::{Model, Thinking};

/// Runs a dispatch of two turns on `model` with the level `asked`: the level
/// and the extra parameters that each call got, and the lines of the log.
async fn run(
    model: &str,
    asked: Thinking,
) -> (Option<RigReasoning>, Option<serde_json::Value>, Vec<String>) {
    let (mut log, writer) = io::pipe().unwrap();
    let subscriber = tracing_subscriber::fmt()
        .with_writer(Arc::new(writer))
        .with_ansi(false)
        .finish();
    let default = tracing::subscriber::set_default(subscriber);
    let mock = RigMockModel::from_turns([
        RigMockTurn::tool_call("c1", "lookup_order", json!({"order_id": "A1"})),
        RigMockTurn::text("Found it."),
    ]);
    let connected = mock.clone();
    let run = mock_run(
        Model::new(model).thinking(asked),
        vec![lookup_order()],
        None,
        Arc::new(move |_| Ok(connected.clone().erase())),
    );
    let mut stored: Vec<Event> = Vec::new();
    let completed = run.drive(&mut stored).await;
    assert_eq!(completed.result.expect("the run settled").text, "Found it.");

    let mut sent = mock
        .requests()
        .into_iter()
        .map(|request| (request.options.reasoning, request.additional_params));
    let (first, second) = (sent.next().unwrap(), sent.next().unwrap());
    assert_eq!(first, second, "both turns ask for the same");
    // It holds the pipe's only writer, so the log ends here.
    drop(default);
    let mut lines = String::new();
    log.read_to_string(&mut lines).unwrap();
    (first.0, first.1, lines.lines().map(str::to_owned).collect())
}

#[tokio::test]
async fn a_level_above_the_models_highest_becomes_that_one_with_one_warning() {
    let (level, _, log) = run("anthropic/claude-opus-4-5", Thinking::Max).await;
    assert_eq!(level, Some(RigEffort::High.into()));
    let [warning] = &log[..] else {
        panic!("one warning for the two turns: {log:?}");
    };
    for part in [
        "WARN",
        "model=anthropic/claude-opus-4-5",
        "asked=max",
        "used=high",
    ] {
        assert!(warning.contains(part), "{part}: {warning}");
    }
}

#[tokio::test]
async fn a_level_the_model_accepts_is_sent_as_asked_and_asks_for_readable_thinking() {
    let (level, extra, log) = run("anthropic/claude-sonnet-5-5", Thinking::Low).await;
    assert_eq!(level, Some(RigEffort::Low.into()));
    assert_eq!(extra, Some(json!({"thinking": {"display": "summarized"}})));
    assert_eq!(log, [""; 0]);
}

#[tokio::test]
async fn each_model_gets_the_nearest_level_it_accepts() {
    let low = Some(RigReasoning::from(RigEffort::Low));
    let high = Some(RigReasoning::from(RigEffort::High));
    let max = Some(RigReasoning::from(RigEffort::Max));
    let off = Some(RigReasoning::Off);
    let (opus_4_5, opus_4_6) = ("anthropic/claude-opus-4-5", "anthropic/claude-opus-4-6");
    let (opus, sonnet) = ("anthropic/claude-opus-5-5", "anthropic/claude-sonnet-5-5");
    let (haiku, gateway) = (
        "anthropic/claude-haiku-4-5",
        "openrouter/anthropic/claude-sonnet-4.6",
    );
    // The level sent, the one a warning names, and if the request asks for
    // readable thinking: only with a level, and of Anthropic's adaptive models.
    for (model, asked, sent, used, readable) in [
        // It has `high` and `max`, and nothing between them.
        (opus_4_6, Thinking::XHigh, high, Some("high"), true),
        // Below its lowest.
        (sonnet, Thinking::Minimal, low, Some("low"), true),
        (sonnet, Thinking::Off, off, None, false),
        // It always thinks.
        (opus, Thinking::Off, low, Some("low"), true),
        // It takes a token budget only.
        (haiku, Thinking::Low, None, Some("none"), false),
        // It does not reason.
        ("openai/gpt-4o", Thinking::Low, None, Some("none"), false),
        ("openai/gpt-4o", Thinking::Off, None, Some("none"), false),
        ("nobody/knows-it", Thinking::Max, max, Some("max"), false),
        // Not adaptive, and not Anthropic's own API.
        (opus_4_5, Thinking::High, high, None, false),
        (gateway, Thinking::Low, low, None, false),
    ] {
        let (level, extra, log) = run(model, asked).await;
        assert_eq!(level, sent, "{model} {asked:?}");
        assert_eq!(extra.is_some(), readable, "{model} {asked:?}");
        assert_eq!(log.len(), usize::from(used.is_some()), "{log:?}");
        if let Some(used) = used {
            assert!(log[0].contains(&format!("used={used}")), "{log:?}");
        }
    }
}
