//! The console view: instances' events as Flue lays them out, each dispatch under its
//! instance's name, plus tool durations and errors.

use anstyle::{AnsiColor, Style};
use futures::{Stream, StreamExt};
use keelrs::event::{AssistantPart, Event, Settled};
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

/// Prints each of `events` until they end; an error is printed, and the events of the
/// other instances in a merged stream keep printing.
pub async fn follow(events: impl Stream<Item = keelrs::Result<StoredEvent>>) {
    let mut events = std::pin::pin!(events);
    while let Some(e) = events.next().await {
        match e {
            Ok(e) => show(&e),
            Err(error) => eprintln!("Stopped printing a conversation: {error}"),
        }
    }
}

/// Prints `e`; prints nothing for an event it does not show.
fn show(e: &StoredEvent) {
    match &e.event {
        Event::Dispatched { .. } => println!(" {INSTANCE_STYLE}▸ {}{INSTANCE_STYLE:#}", e.instance),
        Event::AssistantMessage(m) => {
            for part in &m.content {
                match part {
                    AssistantPart::Reasoning(r) => block(DIM, "thinking", &r.text),
                    AssistantPart::Text(t) => block(BOLD, "assistant", &t.text),
                    AssistantPart::ToolCall(call) => {
                        let arguments: Vec<_> = call
                            .arguments
                            .iter()
                            .map(|(k, v)| format!("{k}={v}"))
                            .collect();
                        let arguments = cut(&arguments.join(" "), MAX_ARGUMENT_CHARS);
                        let name = &call.name;
                        println!("   {DIM}{:<LABEL_WIDTH$}{DIM:#}{name}  {arguments}", "tool");
                    }
                    _ => {}
                }
            }
        }
        Event::ToolResult(r) => {
            let (style, mark) = if r.is_error {
                (FAILED, '✗')
            } else {
                (PASSED, '✓')
            };
            // The mark and the name fill the label; one space always follows,
            // also after a name longer than the label.
            let name = format!("{mark} {}", r.name);
            let width = LABEL_WIDTH - 1;
            println!("   {style}{name:<width$}{style:#} {} ms", r.elapsed_ms);
        }
        Event::Settled(s) => {
            let outcome = match s {
                Settled::Replied { .. } => "replied",
                Settled::Failed { .. } => "failed",
                Settled::Aborted => "aborted",
            };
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
