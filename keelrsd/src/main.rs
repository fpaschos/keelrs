//! keelrsd: talk to a keelrs agent over ACP (the Agent Client Protocol).
//!
//! `keelrsd serve` is the daemon: it hosts the agent and speaks ACP on a local
//! Unix socket. `keelrsd acp` is the pipe between that socket and a client's
//! stdin and stdout. See the crate's README.

mod convert;
mod crew;
mod daemon;
mod pipe;
mod serve;
mod socket;

use std::process::ExitCode;

fn main() -> ExitCode {
    let mut args = std::env::args().skip(1);
    let done = match (args.next().as_deref(), args.next()) {
        (Some("serve"), None) => serve::run(),
        (Some("acp"), None) => pipe::run(),
        _ => {
            eprintln!("usage: keelrsd <serve|acp>");
            return ExitCode::from(2);
        }
    };
    match done {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("keelrsd: {e:#}");
            ExitCode::FAILURE
        }
    }
}
