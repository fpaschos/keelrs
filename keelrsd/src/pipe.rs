//! `keelrsd acp`: tells the daemon of the client's crew, then copies bytes
//! between stdin, stdout and the daemon's socket.

use std::io;
use std::net::Shutdown;
use std::os::unix::net::UnixStream;

use anyhow::{Context as _, Result};

use crate::crew::Crew;
use crate::socket;

/// Copies until either side closes. Plain threads, so that a read of stdin
/// that never returns does not keep the process alive.
pub(crate) fn run() -> Result<()> {
    let path = socket::path()?;
    let mut daemon = UnixStream::connect(&path).with_context(|| {
        format!(
            "no daemon on {}: start `keelrsd serve` in a terminal",
            path.display()
        )
    })?;
    let mut up = daemon.try_clone()?;
    Crew::here().send(&mut up).context("the connection broke")?;
    std::thread::spawn(move || {
        // The daemon sees the end of stdin, and closes its side.
        io::copy(&mut io::stdin().lock(), &mut up)
            .and_then(|_| up.shutdown(Shutdown::Write))
            .ok();
    });
    // Stdout sends each line on as it ends, and an ACP message is one line.
    io::copy(&mut daemon, &mut io::stdout().lock()).context("the connection broke")?;
    Ok(())
}
