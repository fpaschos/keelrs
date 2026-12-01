//! The built-in tools, `read`, `write`, `edit`, `bash`, `grep`, `glob`,
//! `delete` and `move`: sandboxed [`Tool`]s that every turn gets, unless it
//! narrows them with
//! [`only`](crate::agent::BuiltinTools::only). They are built each turn
//! over that turn's sandbox, as the skill tools are, and act only through
//! [`Sandbox`]'s own methods, so they behave alike on every backend.
//!
//! They reuse rig-tools' text logic (`Seen`, `ReadArgs::show`,
//! `edit::apply`, `clip`); what rig-tools keeps private is copied, marked
//! where it is. No Rig type leaves this module (ADR 0004, rule 2).
//!
//! [`structured`] holds `finish_structured`, the built-in a dispatch that asks
//! for a structured result gets.

use std::path::PathBuf;

use rig_core::tool::{ToolErrorKind, ToolExecutionError};
use rig_tools::{MAX_FILE_BYTES, Seen};

use crate::Tool;
use crate::sandbox::{Contents, Listing, Sandbox, SandboxError, SandboxId, SandboxPath};
use crate::tool::{FailKind, Failed};

mod bash;
mod edit;
mod files;
mod glob;
mod grep;
mod read;
pub(crate) mod structured;
mod write;

#[cfg(test)]
mod tests;

/// The built-in tools' names, in the order the model sees them.
pub(crate) const NAMES: [&str; 8] = [
    "read", "write", "edit", "bash", "grep", "glob", "delete", "move",
];

/// What the built-in tools remember for one agent instance: what the model
/// last read or left in each file of its current sandbox. In memory only,
/// and correct when empty, so losing it costs only a fresh read.
#[derive(Debug, Default)]
pub(crate) struct Caches(Option<(SandboxId, Seen)>);

impl Caches {
    /// What this instance has seen in the sandbox `id`; empty when the last
    /// turn's sandbox was another.
    pub(crate) fn seen(&mut self, id: SandboxId) -> Seen {
        match &self.0 {
            Some((current, seen)) if *current == id => seen.clone(),
            _ => self.0.insert((id, Seen::default())).1.clone(),
        }
    }
}

/// The built-in tools `names` (from [`NAMES`], in its order) over
/// `sandbox`, sharing `seen`.
pub(crate) fn tools(sandbox: &Sandbox, seen: &Seen, names: &[&str]) -> Vec<Tool> {
    names
        .iter()
        .map(|name| match *name {
            "read" => read::tool(seen.clone()),
            "write" => write::tool(seen.clone()),
            "edit" => edit::tool(seen.clone()),
            "bash" => bash::tool(sandbox.shell()),
            "grep" => grep::tool(),
            "glob" => glob::tool(),
            "delete" => files::delete_tool(seen.clone()),
            "move" => files::move_tool(seen.clone()),
            other => unreachable!("`{other}` is not a built-in tool"),
        })
        .collect()
}

/// What a built-in tool's call settles to.
type Out = Result<String, ToolExecutionError>;

/// A built-in's refusal as keelrs keeps it, its kind kept. The built-ins
/// use only Rig's plain constructors, so its message is all the model reads.
impl From<ToolExecutionError> for Failed {
    fn from(e: ToolExecutionError) -> Self {
        let kind = match e.kind() {
            ToolErrorKind::InvalidArgs => FailKind::InvalidArgs,
            ToolErrorKind::NotFound => FailKind::NotFound,
            ToolErrorKind::PermissionDenied => FailKind::PermissionDenied,
            ToolErrorKind::Timeout => FailKind::Timeout,
            _ => FailKind::Other,
        };
        Self::new(kind, e.message())
    }
}

/// `path` from the work dir, canonical; a refusal names `path` as the model sent it.
async fn place(sb: &Sandbox, path: &str) -> Result<SandboxPath, ToolExecutionError> {
    sb.canonical(path).await.map_err(|e| fail(path, e))
}

/// What `grep` and `glob` list: hidden files too only with `hidden`.
fn listing(hidden: bool) -> Listing {
    if hidden {
        Listing::Hidden
    } else {
        Listing::Visible
    }
}

/// Drops `lines` from the end until, joined by `\n`, they fit in `max`
/// bytes; whether any was dropped.
fn fit(lines: &mut Vec<String>, max: usize) -> bool {
    let mut used = 0;
    let kept = lines
        .iter()
        .take_while(|line| {
            used += line.len() + 1;
            used <= max + 1
        })
        .count();
    let cut = kept < lines.len();
    lines.truncate(kept);
    cut
}

/// The key a canonical path has in [`Seen`].
fn key(path: &SandboxPath) -> PathBuf {
    PathBuf::from(path.as_str())
}

/// `path`, canonical, as the model names it: relative to the canonical
/// `work_dir`, as `read` takes it.
fn relative(work_dir: &SandboxPath, path: &SandboxPath) -> String {
    match path.as_str().strip_prefix(work_dir.as_str()) {
        Some(below) => below.trim_start_matches('/').to_owned(),
        None => path.to_string(),
    }
}

/// The whole UTF-8 text of `path` (`sent` as the model gave it); refused
/// over [`MAX_FILE_BYTES`].
async fn read_text(
    sb: &Sandbox,
    path: &SandboxPath,
    sent: &str,
) -> Result<String, ToolExecutionError> {
    let contents = sb
        .read(path.as_str(), MAX_FILE_BYTES + 1)
        .await
        .map_err(|e| fail(sent, e))?;
    text_of(contents, sent)
}

/// `contents` as the whole UTF-8 text of the file `sent`; refused when
/// that file is over [`MAX_FILE_BYTES`], so `contents` holds only part of it.
fn text_of(contents: Contents, sent: &str) -> Result<String, ToolExecutionError> {
    if contents.size > MAX_FILE_BYTES {
        return Err(ToolExecutionError::invalid_args(format!(
            "{sent} is larger than {} MB",
            MAX_FILE_BYTES / (1024 * 1024)
        )));
    }
    String::from_utf8(contents.bytes).map_err(|_| {
        ToolExecutionError::invalid_args(format!("{sent} is not a text file (not UTF-8)"))
    })
}

/// A sandbox error worded for the model, naming `sent`, the path as it gave it.
// Copied from rig-tools 0.47.1 src/workspace.rs (`text_error`), over keelrs's errors.
fn fail(sent: &str, error: crate::Error) -> ToolExecutionError {
    use std::io::ErrorKind;
    let crate::Error::Sandbox(error) = error else {
        return ToolExecutionError::other(error.to_string());
    };
    match error {
        SandboxError::Io {
            kind: ErrorKind::NotFound,
            ..
        } => ToolExecutionError::not_found(format!("{sent}: no such file")),
        // `list`'s own refusal, such as a bad glob, says what was wrong.
        SandboxError::Io {
            operation: "list",
            kind: ErrorKind::InvalidInput,
            message,
            ..
        } => ToolExecutionError::invalid_args(message),
        SandboxError::Io {
            kind: ErrorKind::InvalidInput | ErrorKind::IsADirectory,
            ..
        } => ToolExecutionError::invalid_args(format!("{sent} is not a regular file")),
        SandboxError::OutsideWorkDir { .. } => {
            ToolExecutionError::permission_denied(format!("{sent} is outside the work dir"))
        }
        SandboxError::Io {
            kind: ErrorKind::PermissionDenied,
            message,
            ..
        } => ToolExecutionError::permission_denied(format!("{sent}: {message}")),
        SandboxError::Io { message, .. } => ToolExecutionError::other(format!("{sent}: {message}")),
        other => ToolExecutionError::other(other.to_string()),
    }
}
