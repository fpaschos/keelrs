//! The agent every session talks to, and one client's ACP connection.

use std::collections::HashMap;
use std::pin::pin;
use std::sync::Arc;

use agent_client_protocol::schema::ProtocolVersion;
use agent_client_protocol::v1::ConnectionTo;
use agent_client_protocol::v1::schema::{
    AgentCapabilities, CancelNotification, Implementation, InitializeRequest, InitializeResponse,
    NewSessionRequest, NewSessionResponse, PromptRequest, PromptResponse, SessionCapabilities,
    SessionId, SessionNotification, SessionSystemPromptCapabilities, SessionUpdate, StopReason,
};
use agent_client_protocol::{
    Agent as AcpAgent, ByteStreams, Client, Error, on_receive_notification, on_receive_request,
};
use futures::{Stream, StreamExt as _};
use keelrs::event::Event;
use keelrs::sandbox::{self, Sandbox};
use keelrs::store::StoredEvent;
use keelrs::{Agent, AgentContext, AgentInstance, DispatchId, InstanceId, Runtime, RuntimeBuilder};
use parking_lot::Mutex;
use serde::{Deserialize, Serialize};
use tokio::io::{AsyncRead, AsyncWrite};
use tokio_util::compat::{TokioAsyncReadCompatExt as _, TokioAsyncWriteCompatExt as _};

use crate::convert::{failed, instructions, refused, stop_reason, text, updates};

#[cfg(test)]
mod tests;

const MODEL: &str = "anthropic/claude-sonnet-5-5";

/// What makes the generic agent a session's own.
#[derive(Debug, Serialize, Deserialize)]
struct Role {
    instructions: String,
}

/// Each session's folder. An entry stays after its client left, for the
/// message that may still run.
type Folders = Arc<Mutex<HashMap<InstanceId, Sandbox>>>;

/// The conversations one client opened.
type Sessions = Mutex<HashMap<SessionId, AgentInstance>>;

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
                cx.use_model(MODEL);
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

    /// Speaks ACP on `stream` until the client closes it. A message that still
    /// runs then goes on: a closed pipe detaches, it does not cancel.
    pub(crate) async fn talk(
        self: Arc<Self>,
        stream: impl AsyncRead + AsyncWrite + Send + 'static,
    ) {
        let (read, write) = tokio::io::split(stream);
        // The sessions this client opened: no other client reaches them.
        let opened: Arc<Sessions> = Arc::default();
        let (prompted, cancelled) = (Arc::clone(&opened), Arc::clone(&opened));
        let ended = AcpAgent
            .v1()
            .name("keelrsd")
            .on_receive_request(
                async |_: InitializeRequest, responder, _| responder.respond(hello()),
                on_receive_request!(),
            )
            .on_receive_request(
                async move |new: NewSessionRequest, responder, _| {
                    let instance = self.open(new).await?;
                    let id = SessionId::new(instance.id().as_str());
                    opened.lock().insert(id.clone(), instance);
                    responder.respond(NewSessionResponse::new(id))
                },
                on_receive_request!(),
            )
            .on_receive_request(
                async move |prompt: PromptRequest, responder, client: ConnectionTo<Client>| {
                    let id = prompt.session_id;
                    let instance = session(&prompted, &id)?;
                    // Dispatched before the client's next message is read, so a
                    // cancel that follows finds it.
                    let receipt = instance
                        .dispatch(text(&prompt.prompt)?)
                        .await
                        .map_err(failed)?;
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
                    let instance = session(&cancelled, &cancel.session_id)?;
                    instance.abort().await.map_err(failed)
                },
                on_receive_notification!(),
            )
            .connect_to(ByteStreams::new(write.compat_write(), read.compat()))
            .await;
        if let Err(error) = ended {
            tracing::warn!(%error, "a connection broke");
        }
    }

    /// A new conversation in the folder `new` names.
    async fn open(&self, new: NewSessionRequest) -> Result<AgentInstance, Error> {
        if !new.cwd.is_absolute() {
            return Err(refused(format!(
                "cwd is not an absolute path: {}",
                new.cwd.display()
            )));
        }
        let instructions = instructions(new.system_prompt.as_ref())?;
        let folder = sandbox::local()
            .root(new.cwd)
            .open()
            .await
            .map_err(refused)?;
        let id = InstanceId::fresh();
        self.folders.lock().insert(id.clone(), folder);
        self.runtime
            .instance_with(&self.agent, id, Role { instructions })
            .map_err(failed)
    }
}

/// The conversation `id` of `opened`.
fn session(opened: &Sessions, id: &SessionId) -> Result<AgentInstance, Error> {
    let instance = opened.lock().get(id).cloned();
    instance.ok_or_else(|| refused(format!("no session {id}")))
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
            return stop_reason(settled);
        }
        for update in updates(&stored.event) {
            show(update)?;
        }
    }
    Err(failed(
        "the conversation stopped before this message settled: send it again",
    ))
}
