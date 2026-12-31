//! The agent every session talks to, and one client's ACP connection.

use std::collections::HashMap;
use std::pin::pin;
use std::sync::Arc;

use agent_client_protocol::schema::ProtocolVersion;
use agent_client_protocol::v1::ConnectionTo;
use agent_client_protocol::v1::schema::{
    AgentCapabilities, CancelNotification, Implementation, InitializeRequest, InitializeResponse,
    NewSessionRequest, NewSessionResponse, PromptRequest, PromptResponse, SessionCapabilities,
    SessionId, SessionNotification, SessionSystemPromptCapabilities, SessionUpdate,
    SetSessionConfigOptionRequest, SetSessionConfigOptionResponse, StopReason,
};
use agent_client_protocol::{
    Agent as AcpAgent, ByteStreams, Client, Error, on_receive_notification, on_receive_request,
};
use futures::{Stream, StreamExt as _};
use keelrs::event::Event;
use keelrs::sandbox::{self, Sandbox};
use keelrs::store::StoredEvent;
use keelrs::{
    Agent, AgentContext, AgentInstance, DispatchId, InstanceId, Model, Runtime, RuntimeBuilder,
    Thinking,
};
use parking_lot::Mutex;
use serde::{Deserialize, Serialize};
use tokio::io::{AsyncRead, AsyncWrite, BufReader};
use tokio_util::compat::{TokioAsyncReadCompatExt as _, TokioAsyncWriteCompatExt as _};

use crate::convert::{
    SetModelRequest, SetModelResponse, event_to_acp, failed, instructions_from_acp, refused,
    settled_to_acp, text_from_acp, thinking_from_acp, thinking_to_acp,
};
use crate::crew::Crew;

#[cfg(test)]
mod tests;

/// The model of a session whose client sets none.
const MODEL: &str = "anthropic/claude-sonnet-5-5";

/// The thinking level of a session whose client sets none.
const THINKING: Thinking = Thinking::Low;

/// What makes the generic agent a session's own.
#[derive(Debug, Clone, Serialize, Deserialize)]
struct Role {
    model: String,
    thinking: Thinking,
    instructions: String,
}

/// Each session's folder. An entry stays after its client left, for the
/// message that may still run.
type Folders = Arc<Mutex<HashMap<InstanceId, Sandbox>>>;

/// The conversations one client opened.
type Sessions = Mutex<HashMap<SessionId, Session>>;

/// A conversation. Its instance is created at the first message, because the
/// role is fixed from then on.
enum Session {
    New(InstanceId, Role),
    Started(AgentInstance),
}

/// The runtime with its one agent.
pub(crate) struct Daemon {
    runtime: Runtime,
    agent: Agent<Role>,
    folders: Folders,
}

impl Daemon {
    /// Starts the agent on a runtime with the settings of `runtime`.
    pub(crate) fn start(runtime: RuntimeBuilder) -> keelrs::Result<Self> {
        let folders = Folders::default();
        let agent = Agent::new("generic", {
            let folders = Arc::clone(&folders);
            move |cx: &mut AgentContext<Role>| {
                cx.use_model(Model::new(&cx.data().model).thinking(cx.data().thinking));
                // `open` puts it there before the instance exists.
                let folder = folders.lock()[cx.id()].clone();
                cx.use_sandbox(&folder);
                cx.data().instructions.clone()
            }
        });
        Ok(Self {
            runtime: runtime.start([&agent])?,
            agent,
            folders,
        })
    }

    /// Reads the client's [`Crew`] from `stream`, then speaks ACP on it until
    /// the client closes it. A message that still runs then goes on: a closed
    /// pipe detaches, it does not cancel. But a crew stops its agent by closing
    /// the pipe, and gives its work to another, so there it cancels.
    pub(crate) async fn talk(
        self: Arc<Self>,
        stream: impl AsyncRead + AsyncWrite + Send + 'static,
    ) {
        let (read, write) = tokio::io::split(stream);
        let mut read = BufReader::new(read);
        let crew = match Crew::receive(&mut read).await {
            Ok(crew) => crew,
            Err(error) => {
                tracing::warn!(%error, "a connection did not start as `keelrsd acp` starts one");
                return;
            }
        };
        let stops = crew.has_agent();
        // The sessions this client opened: no other client reaches them.
        let opened: Arc<Sessions> = Arc::default();
        let (modelled, levelled) = (Arc::clone(&opened), Arc::clone(&opened));
        let prompted = Arc::clone(&opened);
        let (cancelled, left) = (Arc::clone(&opened), Arc::clone(&opened));
        let daemon = Arc::clone(&self);
        let ended = AcpAgent
            .v1()
            .name("keelrsd")
            .on_receive_request(
                async |_: InitializeRequest, responder, _| responder.respond(hello()),
                on_receive_request!(),
            )
            .on_receive_request(
                async move |new: NewSessionRequest, responder, _| {
                    let (id, role) = daemon.open(new, &crew).await?;
                    let session = SessionId::new(id.as_str());
                    let options = vec![thinking_to_acp(role.thinking)];
                    opened
                        .lock()
                        .insert(session.clone(), Session::New(id, role));
                    responder.respond(NewSessionResponse::new(session).config_options(options))
                },
                on_receive_request!(),
            )
            .on_receive_request(
                async move |set: SetModelRequest, responder, _| {
                    change_role(&modelled, &set.session_id, "the model", |role| {
                        role.model = set.model_id;
                    })?;
                    responder.respond(SetModelResponse {})
                },
                on_receive_request!(),
            )
            .on_receive_request(
                async move |set: SetSessionConfigOptionRequest, responder, _| {
                    let thinking = thinking_from_acp(&set)?;
                    change_role(&levelled, &set.session_id, "the thinking level", |role| {
                        role.thinking = thinking;
                    })?;
                    let options = vec![thinking_to_acp(thinking)];
                    responder.respond(SetSessionConfigOptionResponse::new(options))
                },
                on_receive_request!(),
            )
            .on_receive_request(
                async move |prompt: PromptRequest, responder, client: ConnectionTo<Client>| {
                    let id = prompt.session_id;
                    let message = text_from_acp(&prompt.prompt)?;
                    let instance = self.started(&prompted, &id)?;
                    // Dispatched before the client's next message is read, so a
                    // cancel that follows finds it.
                    let receipt = instance.dispatch(message).await.map_err(failed)?;
                    let events = instance.subscribe(receipt.offset()).await.map_err(failed)?;
                    let show = client.clone();
                    client.spawn(async move {
                        let ended = follow(events, receipt.dispatch_id(), |update| {
                            show.send_notification(SessionNotification::new(id.clone(), update))
                        })
                        .await;
                        responder.respond_with_result(ended.map(PromptResponse::new))
                    })
                },
                on_receive_request!(),
            )
            .on_receive_notification(
                async move |cancel: CancelNotification, _| {
                    let instance = match cancelled.lock().get(&cancel.session_id) {
                        Some(Session::Started(instance)) => instance.clone(),
                        Some(Session::New(..)) => return Ok(()),
                        None => return Err(unknown(&cancel.session_id)),
                    };
                    instance.abort().await.map_err(failed)
                },
                on_receive_notification!(),
            )
            .connect_to(ByteStreams::new(write.compat_write(), read.compat()))
            .await;
        if let Err(error) = ended {
            tracing::warn!(%error, "a connection broke");
        }
        if stops {
            let sessions = std::mem::take(&mut *left.lock());
            for session in sessions.into_values() {
                if let Session::Started(instance) = session
                    && let Err(error) = instance.abort().await
                {
                    tracing::warn!(%error, "could not stop a crew's session");
                }
            }
        }
    }

    /// A new conversation in the folder `new` names, its commands with the
    /// variables of `crew`.
    async fn open(&self, new: NewSessionRequest, crew: &Crew) -> Result<(InstanceId, Role), Error> {
        if !new.cwd.is_absolute() {
            return Err(refused(format!(
                "cwd is not an absolute path: {}",
                new.cwd.display()
            )));
        }
        let instructions = instructions_from_acp(new.system_prompt.as_ref())?;
        let mut folder = sandbox::local().root(new.cwd);
        for (name, value) in crew.vars() {
            folder = folder.env(name, value);
        }
        let folder = folder.open().await.map_err(refused)?;
        let id = InstanceId::fresh();
        self.folders.lock().insert(id.clone(), folder);
        let role = Role {
            model: MODEL.to_owned(),
            thinking: THINKING,
            instructions,
        };
        Ok((id, role))
    }

    /// The instance of the conversation `id` of `opened`, created on first use.
    fn started(&self, opened: &Sessions, id: &SessionId) -> Result<AgentInstance, Error> {
        let mut opened = opened.lock();
        let session = opened.get_mut(id).ok_or_else(|| unknown(id))?;
        let (instance, role) = match session {
            Session::Started(instance) => return Ok(instance.clone()),
            Session::New(instance, role) => (instance.clone(), role.clone()),
        };
        let instance = self
            .runtime
            .instance_with(&self.agent, instance, role)
            .map_err(failed)?;
        *session = Session::Started(instance.clone());
        Ok(instance)
    }
}

/// Makes `change`, of `what`, to the role of the conversation `id` of `opened`,
/// unless its first message has fixed the role.
fn change_role(
    opened: &Sessions,
    id: &SessionId,
    what: &str,
    change: impl FnOnce(&mut Role),
) -> Result<(), Error> {
    match opened.lock().get_mut(id) {
        Some(Session::New(_, role)) => {
            change(role);
            Ok(())
        }
        Some(Session::Started(_)) => Err(refused(format!("{what} is fixed at the first message"))),
        None => Err(unknown(id)),
    }
}

fn unknown(id: &SessionId) -> Error {
    refused(format!("no session {id}"))
}

fn hello() -> InitializeResponse {
    let session =
        SessionCapabilities::new().system_prompt(SessionSystemPromptCapabilities::default());
    InitializeResponse::new(ProtocolVersion::V1)
        .agent_capabilities(AgentCapabilities::new().session_capabilities(session))
        .agent_info(Implementation::new("keelrsd", env!("CARGO_PKG_VERSION")))
}

/// Gives `show` what `events` tell of `dispatch`, until it settles.
async fn follow(
    events: impl Stream<Item = keelrs::Result<StoredEvent>>,
    dispatch: DispatchId,
    show: impl Fn(SessionUpdate) -> Result<(), Error>,
) -> Result<StopReason, Error> {
    let mut events = pin!(events);
    while let Some(stored) = events.next().await {
        let stored = stored.map_err(failed)?;
        if stored.dispatch != Some(dispatch) {
            continue;
        }
        if let Event::Settled(settled) = &stored.event {
            return settled_to_acp(settled);
        }
        for update in event_to_acp(&stored.event) {
            show(update)?;
        }
    }
    Err(failed(
        "the conversation stopped before this message settled: send it again",
    ))
}
