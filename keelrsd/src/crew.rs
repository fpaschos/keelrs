//! What a crew (agent-workspace) tells an agent through the environment of its
//! process. That process is the pipe, so the pipe sends it to the daemon as the
//! first line of each connection, before any ACP message.

use std::collections::BTreeMap;
use std::io::{self, Write};

use serde::{Deserialize, Serialize};
use tokio::io::{AsyncBufRead, AsyncBufReadExt as _};

/// The variables a session's commands get from the pipe's environment.
const NAMES: [&str; 4] = [
    "AGENT_WORKSPACE_AGENT",
    "AGENT_WORKSPACE_PROJECT",
    "BEADS_ACTOR",
    "BEADS_DIR",
];

/// Those of [`NAMES`] that are set, with their values.
#[derive(Debug, Serialize, Deserialize)]
#[serde(transparent)]
pub(crate) struct Crew(BTreeMap<String, String>);

impl Crew {
    /// What this process was given.
    pub(crate) fn here() -> Self {
        let set = NAMES
            .into_iter()
            .filter_map(|name| Some((name.to_owned(), std::env::var(name).ok()?)));
        Self(set.collect())
    }

    /// Whether the client is an agent of a crew.
    pub(crate) fn has_agent(&self) -> bool {
        self.0.contains_key("AGENT_WORKSPACE_AGENT")
    }

    /// Each variable's name and value.
    pub(crate) fn vars(&self) -> impl Iterator<Item = (&String, &String)> {
        self.0.iter()
    }

    /// Writes the connection's first line.
    pub(crate) fn send(&self, mut to: impl Write) -> io::Result<()> {
        writeln!(to, "{}", serde_json::to_string(self)?)
    }

    /// Reads the connection's first line, and nothing after it.
    pub(crate) async fn receive(from: &mut (impl AsyncBufRead + Unpin)) -> io::Result<Self> {
        let mut line = String::new();
        from.read_line(&mut line).await?;
        Ok(serde_json::from_str(&line)?)
    }
}
