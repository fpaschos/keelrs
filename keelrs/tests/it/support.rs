//! What the tests share: temp dirs, sandboxes on them, and agents on a scripted model.

use std::convert::Infallible;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use assert_fs::TempDir;
use assert_fs::prelude::*;
use keelrs::sandbox::{self, Sandbox};
use keelrs::store::{Epoch, Seq, Store, StoreBackend, StoreError, StoredEvent};
use keelrs::testing::{Request, ScriptedModel};
use keelrs::{
    Agent, AgentContext, AgentInstance, Error, InstanceId, Outcome, Reply, Runtime, Skill, Tool,
    ToolCall,
};
use schemars::JsonSchema;
use serde::Deserialize;
use serde_json::{Value, json};
use tokio::sync::Notify;
use tokio::time::{Instant, timeout};

/// A fresh dir under the system temp dir, removed on drop. Its path is
/// canonical (on macOS the temp dir is behind a symlink), as a sandbox sees it.
pub(crate) fn temp_dir() -> TempDir {
    TempDir::new_in(std::env::temp_dir().canonicalize().unwrap()).unwrap()
}

/// Writes `contents` at `relative` in `dir`, creating its folders.
pub(crate) fn write(dir: &TempDir, relative: &str, contents: &str) {
    dir.child(relative).write_str(contents).unwrap();
}

/// Writes `<root>/<folder>/SKILL.md` in `dir`, naming the skill `name`.
pub(crate) fn skill(dir: &TempDir, root: &str, folder: &str, name: &str, description: &str) {
    let text = format!("---\nname: {name}\ndescription: {description}\n---\nBody of {name}.\n");
    write(dir, &format!("{root}/{folder}/SKILL.md"), &text);
}

/// A local sandbox rooted at `dir`.
pub(crate) async fn open(dir: &TempDir) -> Sandbox {
    sandbox::local().root(dir.path()).open().await.unwrap()
}

/// How long a test waits for a dispatch that should settle.
pub(crate) const TIMEOUT: Duration = Duration::from_secs(10);

pub(crate) fn is_aborted<T>(result: &keelrs::Result<T>) -> bool {
    matches!(
        result,
        Err(Error::Run {
            outcome: Outcome::Aborted,
            ..
        })
    )
}

pub(crate) fn is_failed<T>(result: &keelrs::Result<T>) -> bool {
    matches!(
        result,
        Err(Error::Run {
            outcome: Outcome::Failed { .. },
            ..
        })
    )
}

pub(crate) fn is_fenced<T>(result: &keelrs::Result<T>) -> bool {
    matches!(result, Err(Error::Store(StoreError::Fenced { .. })))
}

pub(crate) fn is_held<T>(result: &keelrs::Result<T>) -> bool {
    matches!(result, Err(Error::Store(StoreError::Held { .. })))
}

pub(crate) fn is_unavailable<T>(result: &keelrs::Result<T>) -> bool {
    matches!(result, Err(Error::InstanceUnavailable { .. }))
}

/// Waits until `model` got `n` requests.
pub(crate) async fn until_requests(model: &ScriptedModel, n: usize) {
    timeout(TIMEOUT, async {
        while model.requests().len() < n {
            tokio::time::sleep(Duration::from_millis(5)).await;
        }
    })
    .await
    .expect("the model is called");
}

/// Runs `call` until a dropped runtime no longer holds the instance's lease.
pub(crate) async fn once_free<T, F>(mut call: impl FnMut() -> F) -> keelrs::Result<T>
where
    F: Future<Output = keelrs::Result<T>>,
{
    for _ in 0..100 {
        match call().await {
            Err(Error::Store(StoreError::Held { .. })) => {
                tokio::time::sleep(Duration::from_millis(10)).await;
            }
            other => return other,
        }
    }
    panic!("the lease was never released");
}

/// An agent on the scripted model whose `declare` calls `use_sandbox` itself.
pub(crate) fn sandboxed_agent(
    declare: impl Fn(&mut AgentContext) + Send + Sync + 'static,
) -> Agent {
    Agent::new("scripted", move |cx: &mut AgentContext| {
        // The runtime's scripted model answers in its place.
        cx.use_model("scripted/model");
        declare(cx);
        String::new()
    })
}

/// An agent on the scripted model with no built-ins, in a sandbox (the
/// system temp dir) its tools never touch.
pub(crate) async fn agent(declare: impl Fn(&mut AgentContext) + Send + Sync + 'static) -> Agent {
    let sb = sandbox::local()
        .root(std::env::temp_dir())
        .open()
        .await
        .unwrap();
    sandboxed_agent(move |cx| {
        cx.use_sandbox(&sb).only([]);
        declare(cx);
    })
}

/// A runtime on `store` hosting `agent`, its turns answered by `model`.
pub(crate) fn runtime_on(store: &Store, agent: &Agent, model: &ScriptedModel) -> Runtime {
    Runtime::builder()
        .store(store.clone())
        .model(model.clone())
        .start([agent])
        .unwrap()
}

/// A fresh instance of `agent` on a runtime of its own (dropped with it),
/// its turns answered by `model`.
pub(crate) fn instance(agent: &Agent, model: &ScriptedModel) -> (Runtime, AgentInstance) {
    let runtime = runtime_on(&Store::in_memory(), agent, model);
    let instance = runtime.instance(agent, InstanceId::fresh()).unwrap();
    (runtime, instance)
}

/// Asks `instance` `message`, failing the test if it does not settle in time.
pub(crate) async fn ask(instance: &AgentInstance, message: &str) -> keelrs::Result<Reply> {
    timeout(TIMEOUT, instance.ask(message))
        .await
        .expect("the dispatch settles")
}

/// Asks a fresh instance of `agent` `message`, answered by `model`; the reply's text.
pub(crate) async fn scripted(
    agent: &Agent,
    model: &ScriptedModel,
    message: &str,
) -> keelrs::Result<String> {
    let (_runtime, instance) = instance(agent, model);
    let reply = ask(&instance, message).await?;
    Ok(reply.text().to_owned())
}

pub(crate) fn clock() -> Tool {
    Tool::host(
        "current_time",
        "The current time.",
        async |_: ToolCall<()>| Ok::<_, Infallible>("noon"),
    )
}

#[derive(Deserialize, JsonSchema)]
struct Order {
    order_id: String,
}

pub(crate) fn lookup_order() -> Tool {
    Tool::host(
        "lookup_order",
        "Look up an order.",
        async |call: ToolCall<Order>| {
            Ok::<_, Infallible>(json!({"order": call.data.order_id, "call": call.id}))
        },
    )
}

/// The reason a dispatch failed with.
pub(crate) fn reason<T: std::fmt::Debug>(result: keelrs::Result<T>) -> String {
    match result {
        Err(Error::Run {
            outcome: Outcome::Failed { reason },
            ..
        }) => reason,
        other => panic!("expected a failed run, got {other:?}"),
    }
}

/// The tool results among `messages`, in order: `result:<text>` or `error:<text>`.
pub(crate) fn tool_results(messages: &[String]) -> Vec<String> {
    messages
        .iter()
        .filter(|m| m.starts_with("result:") || m.starts_with("error:"))
        .cloned()
        .collect()
}

/// Every tool result the model's last request carried.
pub(crate) fn last_results(model: &ScriptedModel) -> Vec<String> {
    let requests = model.requests();
    tool_results(&requests.last().expect("the model was called").messages)
}

/// The arguments of one `edit` of `path`, replacing `old` with `new`.
pub(crate) fn edit(path: &str, old: &str, new: &str) -> Value {
    json!({"path": path, "edits": [{"old_text": old, "new_text": new}]})
}

/// What `agent`'s first turn sent a model that replies "Done.".
pub(crate) async fn first_request(agent: &Agent) -> Request {
    let model = ScriptedModel::new().reply("Done.");
    scripted(agent, &model, "Go").await.unwrap();
    model.requests().remove(0)
}

pub(crate) fn haiku() -> Skill {
    Skill::new("haiku", "Write a haiku.", "Three lines: 5, 7, 5.").unwrap()
}

pub(crate) fn sonnet() -> Skill {
    Skill::new("sonnet", "Write a sonnet.", "Fourteen lines.")
        .unwrap()
        .file("references/forms.md", "Petrarchan or Shakespearean.")
        .unwrap()
}

/// The names of the tools a request declared.
pub(crate) fn tool_names(request: &Request) -> Vec<&str> {
    request
        .tools
        .iter()
        .map(|tool| tool["name"].as_str().unwrap())
        .collect()
}

/// One stream in memory, as the in-memory store keeps it, with failures the
/// test switches on.
#[derive(Clone, Default)]
pub(crate) struct Faulty(Arc<State>);

#[derive(Default)]
struct State {
    stream: Mutex<Stream>,
    appends: AtomicUsize,
    /// The append (counted from 1) that fails as fenced once `gate` opens; 0 for none.
    failing_append: AtomicUsize,
    /// Notified when the failing append is reached.
    reached: Notify,
    gate: Notify,
    renewals_fail: AtomicBool,
}

#[derive(Default)]
struct Stream {
    epoch: u64,
    expires: Option<Instant>,
    events: Vec<StoredEvent>,
}

impl Faulty {
    /// Fails the `n`-th append, once the test calls `fail`.
    pub(crate) fn hold_append(&self, n: usize) {
        self.0.failing_append.store(n, Ordering::SeqCst);
    }

    /// Waits until the held append is reached.
    pub(crate) async fn reached(&self) {
        timeout(TIMEOUT, self.0.reached.notified())
            .await
            .expect("the held append is reached");
    }

    /// Lets the held append fail.
    pub(crate) fn fail(&self) {
        self.0.gate.notify_one();
    }

    pub(crate) fn renewals_fail(&self, fail: bool) {
        self.0.renewals_fail.store(fail, Ordering::SeqCst);
    }

    /// Every event stored so far, in order.
    pub(crate) fn events(&self) -> Vec<StoredEvent> {
        self.0.stream.lock().unwrap().events.clone()
    }
}

fn fenced(agent: &str, id: &InstanceId) -> StoreError {
    StoreError::Fenced {
        agent: agent.to_owned(),
        id: id.clone(),
    }
}

#[keelrs::async_trait]
impl StoreBackend for Faulty {
    async fn acquire(
        &self,
        agent: &str,
        id: &InstanceId,
        ttl: Duration,
    ) -> Result<Epoch, StoreError> {
        let now = Instant::now();
        let mut stream = self.0.stream.lock().unwrap();
        if stream.expires.is_some_and(|expires| expires > now) {
            return Err(StoreError::Held {
                agent: agent.to_owned(),
                id: id.clone(),
            });
        }
        stream.epoch += 1;
        stream.expires = Some(now + ttl);
        Ok(Epoch::new(stream.epoch))
    }

    async fn renew(
        &self,
        agent: &str,
        id: &InstanceId,
        epoch: Epoch,
        ttl: Duration,
    ) -> Result<(), StoreError> {
        let mut stream = self.0.stream.lock().unwrap();
        if self.0.renewals_fail.load(Ordering::SeqCst)
            || stream.epoch != epoch.get()
            || stream.expires.is_none()
        {
            return Err(fenced(agent, id));
        }
        stream.expires = Some(Instant::now() + ttl);
        Ok(())
    }

    async fn release(&self, _: &str, _: &InstanceId, epoch: Epoch) -> Result<(), StoreError> {
        // Takes a while, as over a network.
        tokio::time::sleep(Duration::from_millis(20)).await;
        let mut stream = self.0.stream.lock().unwrap();
        if stream.epoch == epoch.get() {
            stream.expires = None;
        }
        Ok(())
    }

    async fn read(
        &self,
        _: &str,
        _: &InstanceId,
        after: Seq,
    ) -> Result<Vec<StoredEvent>, StoreError> {
        let stream = self.0.stream.lock().unwrap();
        Ok(stream
            .events
            .iter()
            .filter(|e| e.seq > after)
            .cloned()
            .collect())
    }

    async fn append(
        &self,
        agent: &str,
        id: &InstanceId,
        epoch: Epoch,
        expected: Seq,
        events: &[StoredEvent],
    ) -> Result<(), StoreError> {
        let n = self.0.appends.fetch_add(1, Ordering::SeqCst) + 1;
        if n == self.0.failing_append.load(Ordering::SeqCst) {
            self.0.reached.notify_one();
            self.0.gate.notified().await;
            return Err(fenced(agent, id));
        }
        let mut stream = self.0.stream.lock().unwrap();
        let last = stream.events.last().map_or(Seq::default(), |e| e.seq);
        if stream.epoch != epoch.get() || last != expected {
            return Err(fenced(agent, id));
        }
        stream.events.extend_from_slice(events);
        Ok(())
    }
}
