//! The console view: one instance's events as Flue lays them out, plus tool durations and
//! errors.
//!
//! Reads the JSON by hand until the public event catalog gives typed events; #93 then moves
//! this into a keelrs adapter.

use anstyle::{AnsiColor, Style};
use keelrs::store::StoredEvent;

const INSTANCE_STYLE: Style = AnsiColor::Blue.on_default().bold();
const DIM: Style = Style::new().dimmed();
const BOLD: Style = Style::new().bold();
const PASSED: Style = AnsiColor::Green.on_default();
const FAILED: Style = AnsiColor::Red.on_default();

/// The lines a thinking or assistant block keeps.
const MAX_LINES: usize = 3;
/// The characters of a tool call's arguments shown.
const MAX_ARGUMENT_CHARS: usize = 60;
/// The width of a line's label, such as `thinking`, `tool` or `✓ read`.
const LABEL_WIDTH: usize = 11;
/// Where a block's text starts: after the margin of 3 and the label.
const INDENT: usize = 3 + LABEL_WIDTH;

/// Prints `e`; prints nothing for a kind it does not show.
pub fn show(e: &StoredEvent) {
    let event = &e.event;
    match e.kind.as_str() {
        "dispatched" => println!(" {INSTANCE_STYLE}▸ {}{INSTANCE_STYLE:#}", e.instance),
        "assistant_message" => {
            for part in event["content"].as_array().into_iter().flatten() {
                let text = part["text"].as_str().unwrap_or_default();
                match part["type"].as_str() {
                    Some("reasoning") => block(DIM, "thinking", text),
                    Some("text") => block(BOLD, "assistant", text),
                    Some("tool_call") => {
                        let name = part["name"].as_str().unwrap_or_default();
                        let arguments = cut(&part["arguments"].to_string(), MAX_ARGUMENT_CHARS);
                        println!("   {DIM}{:<LABEL_WIDTH$}{DIM:#}{name}  {arguments}", "tool");
                    }
                    _ => {}
                }
            }
        }
        "tool_result" => {
            let (style, mark) = match event["is_error"].as_bool() {
                Some(true) => (FAILED, '✗'),
                _ => (PASSED, '✓'),
            };
            // The mark and the name fill the label; one space always follows,
            // also after a name longer than the label.
            let name = format!("{mark} {}", event["name"].as_str().unwrap_or_default());
            let width = LABEL_WIDTH - 1;
            println!(
                "   {style}{name:<width$}{style:#} {} ms",
                event["elapsed_ms"]
            );
        }
        "settled" => {
            let outcome = event["outcome"].as_str().unwrap_or_default();
            println!(
                " {INSTANCE_STYLE}● {}  {outcome}{INSTANCE_STYLE:#}",
                e.instance
            );
        }
        _ => {}
    }
}

/// Prints `text` under `label`, cut to [`MAX_LINES`] lines; nothing when it is empty.
fn block(style: Style, label: &str, text: &str) {
    let mut lines = text.trim().lines();
    let Some(first) = lines.next() else { return };
    println!("   {style}{label:<LABEL_WIDTH$}{first}{style:#}");
    for line in lines.by_ref().take(MAX_LINES - 1) {
        println!("{:INDENT$}{style}{line}{style:#}", "");
    }
    if lines.next().is_some() {
        println!("{:INDENT$}{style}…{style:#}", "");
    }
}

/// `text` cut to `max` characters, with `…` when cut.
fn cut(text: &str, max: usize) -> String {
    match text.char_indices().nth(max) {
        Some((at, _)) => format!("{}…", &text[..at]),
        None => text.to_owned(),
    }
}
