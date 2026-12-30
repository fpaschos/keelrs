//! `keelrsd serve`: the daemon's life, from its socket to the signal that stops it.

use std::io::IsTerminal as _;
use std::sync::Arc;
use std::time::Duration;

use anyhow::Result;
use keelrs::Runtime;
use tokio::signal::unix::{SignalKind, signal};
use tracing_subscriber::filter::{LevelFilter, Targets};
use tracing_subscriber::layer::SubscriberExt as _;
use tracing_subscriber::util::SubscriberInitExt as _;

use crate::daemon::Daemon;
use crate::socket::{self, Socket};

/// How long the end waits for file work that is still going on.
const LAST_WORK: Duration = Duration::from_secs(2);

/// Serves until Ctrl-C, SIGTERM or its terminal's end (SIGHUP).
pub(crate) fn run() -> Result<()> {
    // The ACP crate warns of each error that a client gets, without its reason.
    let shown = Targets::new()
        .with_default(LevelFilter::INFO)
        .with_target("agent_client_protocol", LevelFilter::ERROR);
    tracing_subscriber::fmt()
        .with_writer(std::io::stderr)
        .with_ansi(std::io::stderr().is_terminal())
        .finish()
        .with(shown)
        .init();
    let tokio = tokio::runtime::Builder::new_multi_thread()
        .enable_all()
        .build()?;
    let served = tokio.block_on(serve());
    // Each session's command is killed as the Tokio runtime drops the task
    // that drives it, so the process must not end before this returns.
    tokio.shutdown_timeout(LAST_WORK);
    served
}

async fn serve() -> Result<()> {
    let mut interrupt = signal(SignalKind::interrupt())?;
    let mut terminate = signal(SignalKind::terminate())?;
    let mut hangup = signal(SignalKind::hangup())?;
    let daemon = Arc::new(Daemon::start(Runtime::builder())?);
    let socket = Socket::listen()?;
    tracing::info!("listening on {}", socket::path()?.display());
    let accept = async {
        loop {
            match socket.listener.accept().await {
                Ok((stream, _)) => {
                    tokio::spawn(Arc::clone(&daemon).talk(stream));
                }
                // Such as too many open files: the open sessions go on.
                Err(error) => {
                    tracing::warn!(%error, "could not take a connection");
                    tokio::time::sleep(Duration::from_secs(1)).await;
                }
            }
        }
    };
    tokio::select! {
        () = accept => {}
        _ = interrupt.recv() => {}
        _ = terminate.recv() => {}
        _ = hangup.recv() => {}
    }
    tracing::info!("stopping");
    Ok(())
}
