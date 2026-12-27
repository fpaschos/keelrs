//! Flow: three agents make one note. A picker chooses a ready topic with a host tool, a writer
//! writes `note.md` with keelrs's built-in tools, and a reviewer checks it against the house
//! style, a skill only the reviewer has. Its findings go back to the same writer conversation,
//! until it approves or [`MAX_ROUNDS`] run out. Every event of the three goes to stderr.
//!
//! Everything happens in a sandbox in a temp folder, with a cheap model. `scripts/verify.sh`
//! runs it on a file of `cases/`, the topics of one situation.
//!
//! Needs `ANTHROPIC_API_KEY`. Run with
//!
//! ```not_rust
//! cargo run -p example-review-loop [-- <case>]
//! ```

use std::path::Path;

use anyhow::{Context, bail};
use futures::StreamExt;
use keelrs::sandbox::{self, Sandbox};
use keelrs::{
    Agent, AgentContext, AgentInstance, InstanceId, Offset, Runtime, Skill, Tool, ToolCall,
};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

const MODEL: &str = "anthropic/claude-haiku-5-5";
/// Write-then-review rounds before the flow gives up.
const MAX_ROUNDS: usize = 3;

/// The topic a writer and a reviewer work on: their instance data.
#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
struct Topic {
    name: String,
    /// What the note says.
    brief: String,
}

/// The picker's choice.
#[derive(Debug, Deserialize, JsonSchema)]
struct Pick {
    /// The topic to write about, copied as it is; null when no topic is ready.
    topic: Option<Topic>,
}

/// The writer's outcome.
#[derive(Debug, Deserialize, JsonSchema)]
struct Draft {
    /// What was written or changed, in one line.
    summary: String,
}

/// The reviewer's verdict.
#[derive(Debug, Deserialize, JsonSchema)]
struct Review {
    approved: bool,
    /// One actionable sentence per finding; empty when approved.
    findings: Vec<String>,
}

fn picker(cx: &mut AgentContext, sandbox: &Sandbox, topics: &Tool) -> String {
    cx.use_model(MODEL);
    cx.use_sandbox(sandbox).only([]);
    cx.use_tool(topics);
    "Pick the first topic whose `ready` is true, with `topics`. When there is none, pick none."
        .into()
}

fn writer(cx: &mut AgentContext<Topic>, sandbox: &Sandbox) -> String {
    let Topic { name, brief } = cx.data();
    let task = format!("Write a short note about {name} in `note.md`. {brief}");
    cx.use_model(MODEL);
    cx.use_sandbox(sandbox).only(["read", "write", "edit"]);
    task
}

fn reviewer(cx: &mut AgentContext<Topic>, sandbox: &Sandbox, style: &Skill) -> String {
    let Topic { name, brief } = cx.data();
    let task = format!("Review `note.md`, a note about {name}. Its brief: {brief}");
    cx.use_model(MODEL);
    cx.use_sandbox(sandbox).only(["read"]);
    cx.use_skill(style);
    format!("{task}\n\nAsk only for what the brief or the `house-style` skill needs.")
}

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    let case = std::env::args().nth(1).unwrap_or("two-rounds".into());
    let case = Path::new(env!("CARGO_MANIFEST_DIR")).join(format!("cases/{case}.json"));
    let topics = std::fs::read_to_string(&case).with_context(|| case.display().to_string())?;
    let topics = Tool::host(
        "topics",
        "The topics to write about, as JSON.",
        async move |_: ToolCall<()>| Ok::<_, std::convert::Infallible>(topics),
    );
    let style = Skill::new(
        "house-style",
        "The rules every note follows. Use when you review a note.",
        "The last line of a note is exactly `Status: draft`.",
    )?;
    let root = std::env::temp_dir().join(format!("keelrs-review-loop-{}", std::process::id()));
    std::fs::create_dir_all(&root)?;
    let sandbox = sandbox::local().root(&root).open().await?;

    let sb = sandbox.clone();
    let picker = Agent::new("picker", move |cx: &mut AgentContext| {
        picker(cx, &sb, &topics)
    });
    let sb = sandbox.clone();
    let writer = Agent::new("writer", move |cx: &mut AgentContext<Topic>| {
        writer(cx, &sb)
    });
    let sb = sandbox.clone();
    let reviewer = Agent::new("reviewer", move |cx: &mut AgentContext<Topic>| {
        reviewer(cx, &sb, &style)
    });
    let runtime = Runtime::start((&picker, &writer, &reviewer))?;

    // 1. Pick.
    let picking = runtime.instance(&picker, InstanceId::fresh())?;
    log(&picking).await?;
    let Some(topic) = picking.ask_structured::<Pick>("Pick a topic.").await?.topic else {
        println!("Nothing to do: no topic is ready.");
        return Ok(());
    };
    println!("Picked {}", topic.name);

    // 2. Write and review, sending findings back to the same writer conversation.
    let writing = runtime.instance_with(&writer, InstanceId::fresh(), topic.clone())?;
    let reviewing = runtime.instance_with(&reviewer, InstanceId::fresh(), topic)?;
    log(&writing).await?;
    log(&reviewing).await?;
    let mut ask = "Write the note.".to_owned();
    for round in 1..=MAX_ROUNDS {
        let draft = writing.ask_structured::<Draft>(&ask).await?;
        println!("Round {round}: {}", draft.summary);
        let review = reviewing
            .ask_structured::<Review>("Review the note as it is now.")
            .await?;
        if review.approved {
            let note = std::fs::read_to_string(root.join("note.md"))?;
            println!("Approved.\n\n{}", note.trim_end());
            return Ok(());
        }
        ask = format!("Make these changes:\n- {}", review.findings.join("\n- "));
        println!("{ask}");
    }
    bail!("not approved after {MAX_ROUNDS} rounds")
}

/// Prints every event of `instance` to stderr, live, from a task of its own.
async fn log(instance: &AgentInstance) -> anyhow::Result<()> {
    let mut events = instance.subscribe(Offset::Latest).await?;
    tokio::spawn(async move {
        while let Some(event) = events.next().await {
            eprintln!("{event:?}");
        }
    });
    Ok(())
}
