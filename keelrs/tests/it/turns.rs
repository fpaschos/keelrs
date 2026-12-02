//! The tool loop: results reaching the model, concurrency, the turn cap, tool order.

use std::convert::Infallible;
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};

use keelrs::sandbox::Sandbox;
use keelrs::testing::ScriptedModel;
use keelrs::{Agent, AgentContext, Tool, ToolCall};
use schemars::JsonSchema;
use serde::Deserialize;
use serde_json::{Value, json};
use tokio::sync::Barrier;

use crate::support::{
    agent, ask, clock, first_request, instance, last_results, lookup_order, open, reason,
    sandboxed_agent, scripted, temp_dir, tool_names,
};

#[tokio::test]
async fn a_tool_result_reaches_the_model_and_the_run_settles() {
    let agent = agent(|cx| cx.use_tool(clock())).await;
    let model = ScriptedModel::new()
        .calls([("c1", "current_time", json!({}))])
        .reply("It is noon.");
    let reply = scripted(&agent, &model, "Go").await;
    assert_eq!(reply.unwrap(), "It is noon.");
    assert_eq!(
        model.requests()[1].messages,
        ["Go", "call:current_time", "result:noon"]
    );
}

#[tokio::test]
async fn a_sandboxed_tool_gets_the_sandbox_its_turn_declared() {
    let dir = temp_dir();
    let declared = open(&dir).await.work_dir("keelrs-declared");
    let expected = json!({"id": declared.id().to_string(), "dir": declared.dir().to_string()});
    let agent = sandboxed_agent(move |cx| {
        cx.use_sandbox(&declared);
        cx.use_tool(Tool::sandbox(
            "where_am_i",
            "Where the tool runs.",
            async |_: ToolCall<()>, sb: Sandbox| {
                Ok::<_, Infallible>(json!({"id": sb.id().to_string(), "dir": sb.dir().to_string()}))
            },
        ));
    });
    let results = one_call(&agent, "where_am_i", json!({})).await;
    assert_eq!(results, [format!("result:{expected}")]);
}

/// One tool call, then the reply "Done.", and the results the model got.
async fn one_call(agent: &keelrs::Agent, name: &str, arguments: Value) -> Vec<String> {
    let model = ScriptedModel::new()
        .calls([("c1", name, arguments)])
        .reply("Done.");
    scripted(agent, &model, "Go").await.unwrap();
    last_results(&model)
}

#[tokio::test]
async fn a_call_to_an_undeclared_tool_names_the_available_ones() {
    let agent = agent(|cx| cx.use_tool(clock())).await;
    let results = one_call(&agent, "issue_refund", json!({})).await;
    assert_eq!(
        results,
        ["error:tool \"issue_refund\" is not available; available tools: current_time"]
    );
}

#[tokio::test]
async fn one_replys_calls_run_concurrently_and_are_committed_in_call_order() {
    // Each call waits for the other: run one after another, they never finish.
    let barrier = Arc::new(Barrier::new(2));
    let agent = agent(move |cx| {
        for name in ["first", "second"] {
            let barrier = barrier.clone();
            cx.use_tool(Tool::host(
                name,
                "Waits for the other.",
                async move |_: ToolCall<()>| {
                    barrier.wait().await;
                    // c1 ends last, so its result is stored after c2's.
                    if name == "second" {
                        tokio::time::sleep(std::time::Duration::from_millis(50)).await;
                    }
                    Ok::<_, Infallible>(name)
                },
            ));
        }
    })
    .await;
    let model = ScriptedModel::new()
        .calls([("c1", "second", json!({})), ("c2", "first", json!({}))])
        .reply("Done.")
        .reply("Again.");
    // `ask` times out if the calls ran one after another.
    let (_runtime, instance) = instance(&agent, &model);
    ask(&instance, "Go").await.unwrap();
    assert_eq!(last_results(&model), ["result:second", "result:first"]);
    // The next dispatch's history, from the stored events, keeps call order.
    ask(&instance, "Next").await.unwrap();
    assert_eq!(last_results(&model), ["result:second", "result:first"]);
}

#[tokio::test]
async fn reaching_the_turn_cap_fails_the_run() {
    let agent = agent(|cx| cx.use_tool(clock())).await.max_turns(2);
    let model = ScriptedModel::new()
        .calls([("c1", "current_time", json!({}))])
        .calls([("c2", "current_time", json!({}))])
        .reply("Never reached.");
    let failed = scripted(&agent, &model, "Go").await;
    let message = failed.as_ref().unwrap_err().to_string();
    assert!(
        message.starts_with("agent run failed: turn limit (2) reached (dispatch "),
        "{message}"
    );
    assert_eq!(reason(failed), "turn limit (2) reached");
}

#[tokio::test]
async fn use_tools_declares_each_tool_in_order_by_reference() {
    let (clock, lookup) = (clock(), lookup_order());
    let agent = agent(move |cx| cx.use_tools([&lookup, &clock])).await;
    let model = ScriptedModel::new().reply("Done.");
    scripted(&agent, &model, "Go").await.unwrap();
    assert_eq!(
        tool_names(&model.requests()[0]),
        ["lookup_order", "current_time"]
    );
}

/// Arguments declared out of alphabetical order.
#[derive(Deserialize, JsonSchema)]
#[expect(dead_code, reason = "only the schema is read")]
struct Transfer {
    to: String,
    amount: u64,
}

#[tokio::test]
async fn a_tools_parameters_keep_their_declared_order() {
    let tool = Tool::host("transfer", "Move money.", async |_: ToolCall<Transfer>| {
        Ok::<_, Infallible>("sent")
    });
    let agent = agent(move |cx| cx.use_tool(tool.clone())).await;
    let request = first_request(&agent).await;
    let properties: Vec<&str> = request.tools[0]["parameters"]["properties"]
        .as_object()
        .unwrap()
        .keys()
        .map(String::as_str)
        .collect();
    assert_eq!(properties, ["to", "amount"]);
}

#[tokio::test]
async fn a_tool_may_take_a_name_keelrs_has_no_builtin_for() {
    for name in ["task", "finish", "give_up"] {
        let tool = Tool::host(name, "Mine.", async |_: ToolCall<()>| {
            Ok::<_, Infallible>("ran")
        });
        let agent = agent(move |cx| cx.use_tool(tool.clone())).await;
        let reply = scripted(&agent, &ScriptedModel::new().reply("Done."), "Go").await;
        assert!(reply.is_ok(), "{name}: {reply:?}");
    }
}

#[tokio::test]
async fn each_turn_calls_the_model_it_declared() {
    let dir = temp_dir();
    let sb = open(&dir).await;
    let turns = Arc::new(AtomicUsize::new(0));
    let agent = Agent::new("scripted", move |cx: &mut AgentContext| {
        let first = turns.fetch_add(1, Ordering::SeqCst) == 0;
        cx.use_model(if first { "scripted/a" } else { "scripted/b" });
        cx.use_sandbox(&sb).only([]);
        cx.use_tool(clock());
        String::new()
    });
    let model = ScriptedModel::new()
        .calls([("c1", "current_time", json!({}))])
        .reply("It is noon.");
    scripted(&agent, &model, "Go").await.unwrap();
    let models: Vec<String> = model.requests().into_iter().map(|r| r.model).collect();
    assert_eq!(models, ["scripted/a", "scripted/b"]);
}
