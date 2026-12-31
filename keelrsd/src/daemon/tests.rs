//! A client's whole connection, on a scripted model: what reaches the client
//! for each keelrs event, and how each prompt ends.

use std::sync::Arc;
use std::time::Duration;

use assert_fs::TempDir;
use assert_fs::prelude::*;
use keelrs::testing::ScriptedModel;
use keelrs::{DispatchId, Runtime};
use parking_lot::Mutex;
use serde_json::{Value, json};
use tokio::io::{AsyncBufReadExt as _, AsyncWriteExt as _, BufReader, DuplexStream};

use super::{Daemon, follow};

const TIMEOUT: Duration = Duration::from_secs(10);

const DISPATCH: &str = "01a2c8e8-4195-71a2-8aab-8f21a87c9b21";

/// A client that writes and reads the JSON lines itself.
struct Client {
    daemon: BufReader<DuplexStream>,
    /// Every `session/update` so far.
    updates: Vec<Value>,
}

impl Client {
    async fn of(daemon: &Arc<Daemon>) -> Self {
        Self::in_crew(daemon, json!({})).await
    }

    /// A client whose pipe has the variables of `crew`.
    async fn in_crew(daemon: &Arc<Daemon>, crew: Value) -> Self {
        let (ours, theirs) = tokio::io::duplex(64 * 1024);
        tokio::spawn(Arc::clone(daemon).talk(theirs));
        let mut client = Self {
            daemon: BufReader::new(ours),
            updates: Vec::new(),
        };
        client.send(crew).await;
        client
            .call("initialize", json!({"protocolVersion": 1}))
            .await;
        client
    }

    async fn send(&mut self, message: Value) {
        let line = format!("{message}\n");
        self.daemon.write_all(line.as_bytes()).await.unwrap();
    }

    async fn next(&mut self) -> Value {
        let mut line = String::new();
        tokio::time::timeout(TIMEOUT, self.daemon.read_line(&mut line))
            .await
            .expect("the daemon sends a line")
            .unwrap();
        serde_json::from_str(&line).unwrap()
    }

    /// The answer to request `id`; keeps the updates that come before it.
    async fn answer(&mut self, id: u32) -> Value {
        loop {
            let message = self.next().await;
            if message["method"] == "session/update" {
                self.updates.push(message["params"]["update"].clone());
            } else {
                assert_eq!(message["id"], id);
                return message;
            }
        }
    }

    async fn call(&mut self, method: &str, params: Value) -> Value {
        self.send(json!({"jsonrpc": "2.0", "id": 1, "method": method, "params": params}))
            .await;
        self.answer(1).await
    }

    async fn set_model(&mut self, session: &str, model: &str) -> Value {
        let set = json!({"sessionId": session, "modelId": model});
        self.call("session/set_model", set).await
    }

    /// Sets the option `option` of `session`; `value` is the request's own part.
    async fn set_option(&mut self, session: &str, option: &str, mut value: Value) -> Value {
        value["sessionId"] = session.into();
        value["configId"] = option.into();
        self.call("session/set_config_option", value).await
    }

    /// Opens a session in `folder`; its id.
    async fn open(&mut self, folder: &TempDir) -> String {
        let opened = self
            .call(
                "session/new",
                json!({"cwd": folder.path(), "mcpServers": []}),
            )
            .await;
        opened["result"]["sessionId"].as_str().unwrap().to_owned()
    }

    async fn prompt(&mut self, session: &str) -> Value {
        self.call("session/prompt", message(session)).await
    }
}

fn message(session: &str) -> Value {
    json!({"sessionId": session, "prompt": [{"type": "text", "text": "Go."}]})
}

/// The request 2: a prompt in `session`.
fn prompt(session: &str) -> Value {
    json!({"jsonrpc": "2.0", "id": 2, "method": "session/prompt", "params": message(session)})
}

fn cancel(session: &str) -> Value {
    json!({"jsonrpc": "2.0", "method": "session/cancel", "params": {"sessionId": session}})
}

/// A daemon on `model`, a client of it, and a session in an empty folder.
async fn start(model: &ScriptedModel) -> (Arc<Daemon>, Client, TempDir, String) {
    let folder = TempDir::new().unwrap();
    let daemon = Arc::new(Daemon::start(Runtime::builder().model(model.clone())).unwrap());
    let mut client = Client::of(&daemon).await;
    let session = client.open(&folder).await;
    (daemon, client, folder, session)
}

#[tokio::test]
async fn text_tool_calls_and_results_reach_the_client_in_order() {
    let model = ScriptedModel::new()
        .calls([
            ("c1", "bash", json!({"command": "cat note"})),
            ("c2", "read", json!({"path": "missing"})),
        ])
        .reply("All done.");
    let (_daemon, mut client, folder, session) = start(&model).await;
    folder.child("note").write_str("hi\n").unwrap();

    let answer = client.prompt(&session).await;

    assert_eq!(answer["result"]["stopReason"], "end_turn");
    let updates = &client.updates;
    assert_eq!(
        updates[..2],
        [
            json!({
                "sessionUpdate": "tool_call", "toolCallId": "c1", "title": "cat note",
                "kind": "execute", "status": "in_progress", "rawInput": {"command": "cat note"},
            }),
            json!({
                "sessionUpdate": "tool_call", "toolCallId": "c2", "title": "read",
                "kind": "read", "status": "in_progress", "rawInput": {"path": "missing"},
            }),
        ]
    );
    // The two calls run at the same time, so their results come in any order.
    let result = |id: &str| {
        updates[2..4]
            .iter()
            .find(|u| u["sessionUpdate"] == "tool_call_update" && u["toolCallId"] == id)
            .unwrap()
    };
    assert_eq!(result("c1")["status"], "completed");
    assert_eq!(
        result("c1")["content"][0]["content"]["text"],
        "hi\n[exit code 0]"
    );
    assert_eq!(result("c2")["status"], "failed");
    assert_eq!(
        updates[4..],
        [json!({
            "sessionUpdate": "agent_message_chunk",
            "content": {"type": "text", "text": "All done."},
        })]
    );
}

#[tokio::test]
async fn a_cancel_ends_the_prompt_as_cancelled_and_its_call_as_failed() {
    let model = ScriptedModel::new()
        .calls([("c1", "bash", json!({"command": "sleep 30"}))])
        .reply("After the cancel.");
    let (_daemon, mut client, _folder, session) = start(&model).await;
    client.send(prompt(&session)).await;
    let call = client.next().await;
    assert_eq!(call["params"]["update"]["sessionUpdate"], "tool_call");

    client.send(cancel(&session)).await;

    let answer = client.answer(2).await;
    assert_eq!(answer["result"]["stopReason"], "cancelled");
    assert_eq!(client.updates[0]["toolCallId"], "c1");
    assert_eq!(client.updates[0]["status"], "failed");
    let answer = client.prompt(&session).await;
    assert_eq!(answer["result"]["stopReason"], "end_turn");
}

#[tokio::test]
async fn a_cancel_sent_right_after_its_prompt_is_not_lost() {
    let model = ScriptedModel::new().hang();
    let (_daemon, mut client, _folder, session) = start(&model).await;
    let both = format!("{}\n{}\n", prompt(&session), cancel(&session));
    client.daemon.write_all(both.as_bytes()).await.unwrap();

    assert_eq!(client.answer(2).await["result"]["stopReason"], "cancelled");
}

#[tokio::test]
async fn a_failed_message_is_an_error_with_its_reason() {
    // A turn past the end of the script fails.
    let (_daemon, mut client, _folder, session) = start(&ScriptedModel::new()).await;
    let error = &client.prompt(&session).await["error"];
    assert_eq!(error["code"], -32603);
    let reason = error["message"].as_str().unwrap();
    assert!(reason.contains("no turn left"), "{reason}");
}

#[tokio::test]
async fn events_that_end_before_the_message_settles_are_an_error() {
    let dispatch: DispatchId = serde_json::from_value(json!(DISPATCH)).unwrap();
    let ended = follow(futures::stream::empty(), dispatch, |_| Ok(())).await;
    assert!(ended.unwrap_err().message.contains("send it again"));
}

#[tokio::test]
async fn thinking_reaches_the_client_before_the_answer_unless_it_has_no_text() {
    let stored = |seq: u64, kind: &str, event: Value| {
        let row = json!({
            "id": format!("01940000-0000-7000-8000-{seq:012}"), "agent": "generic",
            "instance": "one", "seq": seq, "dispatch": DISPATCH, "at": 1, "type": kind,
            "event": event,
        });
        Ok(serde_json::from_value(row).unwrap())
    };
    let events = futures::stream::iter([
        stored(
            1,
            "assistant_message",
            json!({"elapsed_ms": 1, "content": [
                {"type": "reasoning", "text": "I should count."},
                {"type": "reasoning", "text": ""},
                {"type": "reasoning", "text": "", "redacted": true},
                {"type": "text", "text": "Six."},
            ]}),
        ),
        stored(2, "settled", json!({"outcome": "replied", "text": "Six."})),
    ]);
    let shown = Mutex::new(Vec::new());
    let dispatch: DispatchId = serde_json::from_value(json!(DISPATCH)).unwrap();

    let ended = follow(events, dispatch, |update| {
        shown.lock().push(serde_json::to_value(update).unwrap());
        Ok(())
    })
    .await;

    ended.unwrap();
    let chunk = |kind: &str, text: &str| json!({"sessionUpdate": kind, "content": {"type": "text", "text": text}});
    assert_eq!(
        *shown.lock(),
        [
            chunk("agent_thought_chunk", "I should count."),
            chunk("agent_message_chunk", "Six."),
        ]
    );
}

#[tokio::test]
async fn the_system_prompt_is_the_instructions_and_an_unknown_mode_is_refused() {
    let model = ScriptedModel::new().reply("Hello.");
    let (_daemon, mut client, folder, _) = start(&model).await;
    let mut new = json!({
        "cwd": folder.path(),
        "mcpServers": [],
        "systemPrompt": {"mode": "append", "content": [
            {"type": "text", "text": "Be brief."}, {"type": "text", "text": "Be kind."},
        ]},
    });
    let opened = client.call("session/new", new.clone()).await;
    let session = opened["result"]["sessionId"].as_str().unwrap();
    client.prompt(session).await;
    assert_eq!(
        model.requests()[0].instructions.as_deref(),
        Some("Be brief.\nBe kind.")
    );

    new["systemPrompt"]["mode"] = "override".into();
    let refused = client.call("session/new", new).await;
    assert_eq!(refused["error"]["code"], -32602);
}

#[tokio::test]
async fn a_folder_that_is_not_there_and_a_session_of_another_client_are_refused() {
    let (daemon, mut client, folder, session) = start(&ScriptedModel::new()).await;
    for cwd in ["relative".into(), folder.path().join("missing")] {
        let new = json!({"cwd": cwd, "mcpServers": []});
        let refused = client.call("session/new", new).await;
        assert!(refused["error"]["message"].is_string(), "{refused}");
    }
    let mut other = Client::of(&daemon).await;
    let refused = other.prompt(&session).await;
    assert!(refused["error"]["message"].is_string(), "{refused}");
}

#[tokio::test]
async fn a_model_set_before_the_first_message_is_used_and_refused_after_it() {
    let model = ScriptedModel::new().reply("One.").reply("Two.");
    let (_daemon, mut client, _folder, session) = start(&model).await;

    let set = client
        .set_model(&session, "anthropic/claude-haiku-4-5")
        .await;
    assert_eq!(set["result"], json!({}));
    client.prompt(&session).await;
    let refused = client.set_model(&session, "anthropic/other").await;
    assert_eq!(refused["error"]["code"], -32602);
    client.prompt(&session).await;

    let used: Vec<_> = model.requests().into_iter().map(|r| r.model).collect();
    assert_eq!(used, ["anthropic/claude-haiku-4-5"; 2]);
}

#[tokio::test]
async fn every_level_that_a_session_offers_can_be_set() {
    let (_daemon, mut client, folder, _) = start(&ScriptedModel::new()).await;
    let new = json!({"cwd": folder.path(), "mcpServers": []});
    let opened = client.call("session/new", new).await["result"].clone();
    let session = opened["sessionId"].as_str().unwrap();
    let mut expected = opened["configOptions"].clone();
    assert_eq!(expected[0]["category"], "thought_level");
    assert_eq!(expected[0]["currentValue"], "low");
    let levels = expected[0]["options"].as_array().unwrap().clone();
    let names: Vec<_> = levels.iter().map(|level| level["value"].clone()).collect();
    assert_eq!(
        names,
        ["off", "minimal", "low", "medium", "high", "xhigh", "max"]
    );

    for name in names {
        let set = client
            .set_option(session, "effort", json!({"value": name}))
            .await;
        expected[0]["currentValue"] = name;
        assert_eq!(set["result"]["configOptions"], expected);
    }
}

#[tokio::test]
async fn a_wrong_option_or_level_and_one_after_the_first_message_are_refused() {
    let model = ScriptedModel::new().reply("One.").reply("Two.");
    let (_daemon, mut client, _folder, session) = start(&model).await;
    for (option, value) in [
        ("effort", json!({"value": "huge"})),
        ("effort", json!({"value": "HIGH"})),
        ("effort", json!({"type": "boolean", "value": true})),
        ("model", json!({"value": "low"})),
    ] {
        let refused = client.set_option(&session, option, value).await;
        assert_eq!(refused["error"]["code"], -32602, "{refused}");
    }
    client.prompt(&session).await;

    let late = client
        .set_option(&session, "effort", json!({"value": "high"}))
        .await;

    let reason = late["error"]["message"].as_str().unwrap();
    assert!(reason.contains("first message"), "{reason}");
    let answer = client.prompt(&session).await;
    assert_eq!(answer["result"]["stopReason"], "end_turn");
}

#[tokio::test]
async fn a_cancel_before_the_first_message_leaves_the_session_open() {
    let model = ScriptedModel::new().reply("Hello.");
    let (_daemon, mut client, _folder, session) = start(&model).await;
    client.send(cancel(&session)).await;
    let answer = client.prompt(&session).await;
    assert_eq!(answer["result"]["stopReason"], "end_turn");
}

#[tokio::test]
async fn each_session_has_the_variables_of_its_own_crew() {
    let show = json!({"command": "echo \"[$BEADS_ACTOR]\""});
    let mut model = ScriptedModel::new();
    for _ in 0..3 {
        model = model.calls([("c1", "bash", show.clone())]).reply("Done.");
    }
    let (daemon, mut outsider, folder, alone) = start(&model).await;
    let mut iris = Client::in_crew(&daemon, json!({"BEADS_ACTOR": "iris"})).await;
    let mut otto = Client::in_crew(&daemon, json!({"BEADS_ACTOR": "otto"})).await;
    let (hers, his) = (iris.open(&folder).await, otto.open(&folder).await);

    for (client, session, name) in [
        (&mut iris, hers, "[iris]"),
        (&mut otto, his, "[otto]"),
        (&mut outsider, alone, "[]"),
    ] {
        client.prompt(&session).await;
        let output = &client.updates[1]["content"][0]["content"]["text"];
        assert_eq!(output, &format!("{name}\n[exit code 0]"));
    }
}

#[tokio::test]
async fn a_closed_pipe_stops_the_command_of_a_crews_agent_only() {
    let command = "trap 'touch stopped; exit' TERM; touch started; sleep 2 & wait; touch finished";
    for (crew, end, never) in [
        (
            json!({"AGENT_WORKSPACE_AGENT": "iris"}),
            "stopped",
            "finished",
        ),
        (json!({}), "finished", "stopped"),
    ] {
        let model = ScriptedModel::new().calls([("c1", "bash", json!({"command": command}))]);
        let (daemon, _, folder, _) = start(&model).await;
        let mut client = Client::in_crew(&daemon, crew).await;
        let session = client.open(&folder).await;
        client.send(prompt(&session)).await;
        appears(&folder, "started").await;

        drop(client);

        appears(&folder, end).await;
        assert!(!folder.child(never).exists());
    }
}

/// Waits until `folder` has the file `name`.
async fn appears(folder: &TempDir, name: &str) {
    let there = async {
        while !folder.child(name).exists() {
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
    };
    tokio::time::timeout(TIMEOUT, there).await.expect(name);
}

#[tokio::test]
async fn a_linked_file_reaches_the_model_and_an_image_is_refused() {
    let model = ScriptedModel::new().reply("Read.");
    let (_daemon, mut client, _folder, session) = start(&model).await;
    let link = json!({"type": "resource_link", "name": "a.rs", "uri": "file:///a.rs"});
    let image = json!({"type": "image", "data": "", "mimeType": "image/png"});
    let text = json!({"type": "text", "text": "See"});

    let prompt = json!({"sessionId": session, "prompt": [text, image]});
    let refused = client.call("session/prompt", prompt).await;
    assert_eq!(refused["error"]["code"], -32602);

    let prompt = json!({"sessionId": session, "prompt": [text, link]});
    client.call("session/prompt", prompt).await;
    assert_eq!(model.requests().len(), 1);
    assert_eq!(model.requests()[0].messages, ["See\n[a.rs](file:///a.rs)"]);
}
