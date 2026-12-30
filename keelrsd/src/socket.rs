//! Where the daemon and the pipe meet: `$HOME/.keelrs/keelrsd.sock`.

use std::fs::{self, DirBuilder, File, Permissions, TryLockError};
use std::io::ErrorKind;
use std::os::unix::fs::{DirBuilderExt as _, PermissionsExt as _};
use std::path::PathBuf;

use anyhow::{Context as _, Result, bail};
use tokio::net::UnixListener;

/// The folder of the socket and its lock.
fn folder() -> Result<PathBuf> {
    let home = std::env::home_dir().context("no home folder: set HOME")?;
    Ok(home.join(".keelrs"))
}

/// The socket's path.
pub(crate) fn path() -> Result<PathBuf> {
    Ok(folder()?.join("keelrsd.sock"))
}

/// The daemon's socket, held by one daemon at a time.
pub(crate) struct Socket {
    pub(crate) listener: UnixListener,
    /// Locked for the daemon's life. The system unlocks it when the daemon
    /// ends in any way, so a socket file with no lock is a dead daemon's.
    _lock: File,
}

impl Socket {
    /// Listens at [`path`], in a folder that only the user can enter. Fails
    /// when another daemon does.
    pub(crate) fn listen() -> Result<Self> {
        let (folder, path) = (folder()?, path()?);
        // The mode is set again for a folder that was there with another one.
        DirBuilder::new()
            .recursive(true)
            .mode(0o700)
            .create(&folder)
            .and_then(|()| fs::set_permissions(&folder, Permissions::from_mode(0o700)))
            .with_context(|| format!("could not make {} private", folder.display()))?;
        let lock = path.with_extension("lock");
        let lock =
            File::create(&lock).with_context(|| format!("could not open {}", lock.display()))?;
        match lock.try_lock() {
            Ok(()) => {}
            Err(TryLockError::WouldBlock) => {
                bail!(
                    "another keelrsd serve already listens on {}",
                    path.display()
                )
            }
            Err(TryLockError::Error(e)) => return Err(e).context("could not lock the socket"),
        }
        match fs::remove_file(&path) {
            Err(e) if e.kind() != ErrorKind::NotFound => {
                return Err(e).with_context(|| format!("could not replace {}", path.display()));
            }
            _ => {}
        }
        let listener = UnixListener::bind(&path)
            .and_then(|listener| {
                fs::set_permissions(&path, Permissions::from_mode(0o600))?;
                Ok(listener)
            })
            .with_context(|| format!("could not listen on {}", path.display()))?;
        Ok(Self {
            listener,
            _lock: lock,
        })
    }
}
