//! One dispatch's run on Rig's `AgentRun`: a plain future that persists what
//! it produced through a [`PersistSink`] before it goes on.

use std::collections::HashMap;
use std::sync::Arc;
use std::time::{Duration, SystemTime};

use futures::StreamExt as _;
use futures::stream::FuturesUnordered;
use rig_agent::run::{
    AgentRun as RigAgentRun, AgentRunStep as RigAgentRunStep,
    InvalidToolCallAction as RigInvalidToolCallAction, ModelTurn as RigModelTurn,
    ModelTurnOutcome as RigModelTurnOutcome, PromptError as RigPromptError,
    RetryRequest as RigRetryRequest, RunSpec as RigRunSpec, TurnPolicy as RigTurnPolicy,
    prepare_request,
};
use rig_core::DynModel as RigDynModel;
use rig_core::catalog::Catalog as RigCatalog;
use rig_core::completion::message::turn_failure;
use rig_core::completion::{
    CompletionResponse as RigCompletionResponse, ToolDefinition as RigToolDefinition,
    Usage as RigUsage,
};
use rig_core::driver::RetryPolicy as RigRetryPolicy;
use rig_core::message::{AssistantContent as RigAssistantContent, Message as RigMessage};
use rig_core::operation::Completion as RigCompletion;
use tokio::time::Instant;

use super::call::answer;
use super::convert::{self, ToEvent as _, ToRig as _};
use super::history::Message;
use super::thinking;
use crate::agent::{SettledValue, TurnSetup};
use crate::builtin::structured::{
    FINISH_STRUCTURED, FOOTER, MAX_STRUCTURED_REASKS, REASK, Structured,
};
use crate::builtin::{self, Caches};
use crate::event::{AssistantMessage, Event};
use crate::sandbox::Sandbox;
use crate::skills::catalog::catalog;
use crate::skills::tools::skill_tools;
use crate::{Model, Tool};

/// How many times a failed model call is sent again.
const MAX_RETRIES: u32 = 3;

/// The longest wait before a retry. A provider that asks for more fails the dispatch.
const MAX_RETRY_WAIT: Duration = Duration::from_mins(5);

/// Where a run stores what it produced before it goes on.
///
/// `persist` returns once `events` are stored. When they cannot be stored,
/// it never returns: the owner handles the failure and drops the run. A run
/// never persists an empty batch: `events` holds at least one event.
pub(crate) trait PersistSink: Send {
    async fn persist(&mut self, events: Vec<Event>);
}

/// A run that completed: its last events (stored with `settled`), its result
/// (a reply, or why it failed), and the caches for the next run.
#[derive(Debug)]
pub(crate) struct RunCompleted {
    pub(crate) events: Vec<Event>,
    pub(crate) result: Result<SettledValue, String>,
    pub(crate) caches: Caches,
}

/// Connects the declared model; shared by every run of a runtime.
pub(crate) type Connect =
    Arc<dyn Fn(&Model) -> Result<RigDynModel<RigCompletion>, String> + Send + Sync>;

/// Connects the declared model through Rig's built-in catalog.
pub(crate) fn connect_catalog() -> Connect {
    let catalog = RigCatalog::builtin();
    Arc::new(move |model| {
        catalog
            .connect(model.id.as_str())
            .map_err(|e| e.to_string())
    })
}

/// One dispatch's run on Rig's `AgentRun`, driven to its end by [`drive`](Self::drive).
pub(crate) struct Run {
    setup: TurnSetup,
    pub(super) run: RigAgentRun,
    structured: Option<Structured>,
    reasks: usize,
    /// What this instance's built-in tools remember; handed back at the end.
    caches: Caches,
    connect: Connect,
    /// The declared model this run is connected to; connected again when a turn declares another.
    connected: Option<(Model, RigDynModel<RigCompletion>)>,
    /// Whether this run warned about a thinking level: once is enough.
    warned: bool,
    /// How many of the run's messages were produced so far.
    produced: usize,
}

impl Run {
    /// A run on `text` after `history`, each turn set up by `setup`, its built-in
    /// tools remembering in `caches`, its model connected by `connect`. With
    /// `structured`, the run must end with a successful `finish_structured` call.
    pub(crate) fn new(
        setup: TurnSetup,
        text: String,
        history: Vec<Message>,
        structured: Option<Structured>,
        caches: Caches,
        connect: Connect,
    ) -> Self {
        // The footer is stored with the message it asks a structured result for.
        let text = match structured {
            Some(_) => format!("{text}\n\n{FOOTER}"),
            None => text,
        };
        let run = RigAgentRun::new(RigMessage::user(text))
            .with_history(history)
            .max_turns(setup.max_turns);
        Self {
            setup,
            run,
            structured,
            reasks: 0,
            caches,
            connect,
            connected: None,
            warned: false,
            produced: 0,
        }
    }

    /// Runs the dispatch to its end, persisting each model answer and each
    /// tool result before it goes on.
    pub(crate) async fn drive(mut self, mut sink: impl PersistSink) -> RunCompleted {
        let (events, result) = match self.run_until_settled(&mut sink).await {
            Ok((events, value)) => (events, Ok(value)),
            // The owner adds the closing events.
            Err(reason) => (Vec::new(), Err(reason)),
        };
        RunCompleted {
            events,
            result,
            caches: self.caches,
        }
    }

    /// Steps the run until the dispatch settles. Returns the last events,
    /// which the owner stores with `settled`, and the settled value; an
    /// error is the failure reason, as plain text.
    async fn run_until_settled(
        &mut self,
        sink: &mut impl PersistSink,
    ) -> Result<(Vec<Event>, SettledValue), String> {
        // The last turn's tools, by name, and its sandbox.
        let mut pinned = None;
        // The last model call's usage and time, for the answer it made.
        let mut answered = None;
        let mut step = self.next_step()?;
        loop {
            step = match step {
                RigAgentRunStep::CallModel {
                    prompt, history, ..
                } => {
                    let (tools, called) = self.call_model(&prompt, &history).await?;
                    (pinned, answered) = (Some(tools), Some(called));
                    let next = self.next_step()?;
                    // Persist the answer, unless it is final: then it goes with the last events.
                    if !matches!(next, RigAgentRunStep::Done(_)) {
                        let events = self.produced(answered.take())?;
                        if !events.is_empty() {
                            sink.persist(events).await;
                        }
                    }
                    next
                }
                RigAgentRunStep::CallTools { calls } => {
                    let (tools, sandbox) = pinned
                        .as_ref()
                        .ok_or("the run called tools before any turn setup")?;
                    // One reply's calls run concurrently; Rig commits them in call order.
                    // Each shares the turn's tools.
                    let mut running: FuturesUnordered<_> = calls
                        .into_iter()
                        .map(|call| {
                            let (tools, sandbox) = (Arc::clone(tools), sandbox.clone());
                            async move { answer(call, &tools, &sandbox).await }
                        })
                        .collect();
                    while let Some(answered) = running.next().await {
                        let (answer, result) = answered?;
                        self.run.answer(answer).map_err(|e| e.to_string())?;
                        let mut events = vec![Event::ToolResult(result)];
                        if running.is_empty() {
                            // Rig committed the batch as one message: its results are stored already.
                            self.produced = self.run.messages().len();
                            events.push(Event::ToolResultsCommitted {});
                            // A recorded result ends the dispatch once its whole batch
                            // has run: the last result goes with the last events.
                            if let Some(value) =
                                self.structured.as_ref().and_then(Structured::recorded)
                            {
                                let value = SettledValue {
                                    text: String::new(),
                                    structured: Some(value),
                                };
                                return Ok((events, value));
                            }
                        }
                        sink.persist(events).await;
                    }
                    self.next_step()?
                }
                RigAgentRunStep::Done(response) => {
                    let value = SettledValue {
                        text: response.output(),
                        structured: None,
                    };
                    // The final answer is a last event, stored with `settled`.
                    return Ok((self.produced(answered.take())?, value));
                }
            };
        }
    }

    fn next_step(&mut self) -> Result<RigAgentRunStep, String> {
        self.run.next_step().map_err(|e| match e {
            RigPromptError::MaxTurns { .. } => {
                format!("turn limit ({}) reached", self.setup.max_turns)
            }
            e => e.to_string(),
        })
    }

    /// The run's messages not produced yet, as events: the answer among
    /// them takes `answered`, its call's usage and time. Fails on content
    /// keelrs does not keep.
    fn produced(
        &mut self,
        mut answered: Option<(RigUsage, Duration)>,
    ) -> Result<Vec<Event>, String> {
        let mut events = Vec::new();
        for message in &self.run.messages()[self.produced..] {
            match message.as_ref() {
                RigMessage::Assistant(reply) => {
                    let (usage, elapsed) = answered.take().unwrap_or_default();
                    events.push(Event::AssistantMessage(AssistantMessage {
                        usage: usage.to_event()?,
                        elapsed_ms: convert::millis(elapsed),
                        ..reply.to_event()?
                    }));
                }
                RigMessage::User { content } => events.extend(convert::user_to_events(content)?),
                RigMessage::System { .. } => {}
            }
        }
        self.produced = self.run.messages().len();
        Ok(events)
    }

    /// Sets up the turn and calls the model, leaving its answer with the
    /// run. Returns the turn's tools, by name, and its sandbox, and the
    /// call's usage and time.
    async fn call_model(
        &mut self,
        prompt: &RigMessage,
        history: &[Arc<RigMessage>],
    ) -> Result<((Arc<HashMap<String, Tool>>, Sandbox), (RigUsage, Duration)), String> {
        let turn = self.set_up_turn()?;
        let model = self.connect(&turn.model)?;
        let (response, policy, elapsed) =
            call(model, &turn.spec, turn.definitions, prompt, history).await?;
        let called = (response.usage, elapsed);
        self.accept(&response, policy)?;
        self.reask_if_text(&response)?;
        Ok(((turn.tools, turn.sandbox), called))
    }

    /// Runs the agent function again (ADR 0004) and builds the turn it declared.
    fn set_up_turn(&mut self) -> Result<Turn, String> {
        let declared = self.setup.run();
        let model = declared.model()?.clone();
        let sandbox = declared.sandbox()?.clone();
        let instructions = declared.instructions()?;
        let skills = declared.skills()?;
        let names = declared.builtin_names()?;
        let declared_tools = declared.tools()?;
        // Flue's order: the sandbox built-ins, the skill tools, then the declared ones.
        // The cache is taken only once the turn setup is valid, so a failed one keeps it.
        let tools: Vec<Tool> = builtin::tools(&sandbox, &self.caches.seen(sandbox.id()), &names)
            .into_iter()
            .chain(skill_tools(skills))
            .chain(declared_tools.iter().cloned())
            .chain(self.structured.as_ref().map(|s| s.tool.clone()))
            .collect();
        let definitions = tools.to_rig()?;
        let mut spec = RigRunSpec::new();
        // The skill catalog follows the instructions (How a skill reaches the model).
        let parts: Vec<String> = instructions.into_iter().chain(catalog(skills)).collect();
        spec.preamble = (!parts.is_empty()).then(|| parts.join("\n\n"));
        if let Some(asked) = model.thinking {
            thinking::ask_for(asked, &model, &mut spec, &mut self.warned)?;
        }
        let tools = Arc::new(tools.into_iter().map(|t| (t.name.to_string(), t)).collect());
        Ok(Turn {
            model,
            spec,
            definitions,
            tools,
            sandbox,
        })
    }

    /// The connection to `declared`; connected again when the last turn declared another model.
    fn connect(&mut self, declared: &Model) -> Result<&RigDynModel<RigCompletion>, String> {
        let connected = match self.connected.take() {
            Some(connected) if connected.0 == *declared => connected,
            _ => (declared.clone(), (self.connect)(declared)?),
        };
        Ok(&self.connected.insert(connected).1)
    }

    /// Gives the run the model's answer. A call to a tool this turn did not
    /// declare is skipped with the names it did; its siblings are re-issued next turn.
    fn accept(
        &mut self,
        response: &RigCompletionResponse,
        policy: RigTurnPolicy,
    ) -> Result<(), String> {
        let mut outcome = self
            .run
            .model_response(RigModelTurn::from_policy(response, policy))
            .map_err(|e| e.to_string())?;
        while let RigModelTurnOutcome::NeedsResolution(invalid) = outcome {
            let available = match invalid.available_tools.as_slice() {
                [] => "none".to_owned(),
                names => names.join(", "),
            };
            let skip = RigInvalidToolCallAction::skip(format!(
                "tool \"{}\" is not available; available tools: {available}",
                invalid.tool_name
            ));
            outcome = self
                .run
                .resolve_invalid_tool_call(skip)
                .map_err(|e| e.to_string())?;
        }
        Ok(())
    }

    /// A text ending, when a structured result is asked for, is re-asked
    /// in the same run: the reply stays, the re-ask follows it.
    fn reask_if_text(&mut self, response: &RigCompletionResponse) -> Result<(), String> {
        if self.structured.is_none()
            || turn_failure(
                &response.choice,
                response.head().stop.as_ref(),
                response.finish_reason().as_ref(),
            )
            .is_some()
            || response
                .choice
                .iter()
                .any(|item| matches!(item, RigAssistantContent::ToolCall(_)))
        {
            return Ok(());
        }
        if self.reasks == MAX_STRUCTURED_REASKS {
            return Err(format!(
                "ended without calling `{FINISH_STRUCTURED}` after {} re-asks",
                self.reasks
            ));
        }
        let max_turns = self.setup.max_turns;
        if self.run.turn() >= max_turns {
            return Err(format!(
                "ended without calling `{FINISH_STRUCTURED}`: turn limit ({max_turns}) reached"
            ));
        }
        self.reasks += 1;
        self.run
            .retry_model_turn(RigRetryRequest::Feedback(REASK.to_owned()))
            .map_err(|e| e.to_string())
    }
}

/// One turn's setup, from the agent function's declaration.
struct Turn {
    model: Model,
    /// The instructions, then the skill catalog, and the thinking level.
    spec: RigRunSpec,
    definitions: Vec<Arc<RigToolDefinition>>,
    /// The turn's tools, by name, pinned for the `CallTools` step that follows.
    tools: Arc<HashMap<String, Tool>>,
    sandbox: Sandbox,
}

/// Calls `model` with a turn's `spec` and tool `definitions`, again after a
/// temporary error; returns its answer, the policy the run reads it by, and
/// how long the call that answered took.
async fn call(
    model: &RigDynModel<RigCompletion>,
    spec: &RigRunSpec,
    definitions: Vec<Arc<RigToolDefinition>>,
    prompt: &RigMessage,
    history: &[Arc<RigMessage>],
) -> Result<(RigCompletionResponse, RigTurnPolicy, Duration), String> {
    let capabilities = &model.capabilities().completion;
    let prepared = prepare_request(
        spec,
        capabilities,
        prompt.clone(),
        history,
        definitions,
        None,
        None,
    )
    .map_err(|e| e.to_string())?;
    let policy = prepared.policy.clone();
    // Not Rig's retry layer: it waits as long as the provider asks.
    let retry = RigRetryPolicy::new(MAX_RETRIES);
    let mut retries = 0;
    loop {
        let started = Instant::now();
        let error = match model.call(prepared.request.clone()).await {
            Ok(response) => return Ok((response, policy, started.elapsed())),
            Err(error) => error,
        };
        let class = error.failure_class();
        let wait = retry.delay_for(&error, retries, SystemTime::now());
        if retries == retry.retries || !retry.allows(class) || wait > MAX_RETRY_WAIT {
            return Err(error.to_string());
        }
        tracing::warn!(%class, ?wait, "model call failed, calling again");
        tokio::time::sleep(wait).await;
        retries += 1;
    }
}
