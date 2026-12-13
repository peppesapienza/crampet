//! The session lock (ADR-0016).

use std::fs::{self, File, OpenOptions};
use std::io::ErrorKind;
use std::path::Path;

use crampet_primitives::CrampetError;
use crampet_primitives::error::Code;
use fs4::{FileExt, TryLockError};
use tracing::debug;

/// The lock a session's writer holds while it can write the log (ADR-0016): an exclusive file
/// lock (`flock` on Unix, `LockFileEx` on Windows) that the OS drops when the process dies. Rust
/// opens files close-on-exec on Unix and not inheritable on Windows, so the processes the session
/// starts don't inherit it.
#[derive(Debug)]
pub struct SessionLock {
    file: Option<File>,
}

/// Whether a writer holds a session's lock.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum State {
    /// A writer holds it: the session is alive.
    Held,
    /// Nobody does, and a writer takes it before the first line of the log: it is gone.
    Free,
    /// There's no lock to ask: a session older than the lock, a copied folder, or a file system
    /// without locks.
    Unknown,
    /// There is one but this process can't open it (no descriptors left, not its file), so it
    /// can't say whether a writer is there.
    Unreadable,
}

impl SessionLock {
    /// Creates the lock file, and its folder if needed, and takes the lock. A file system without
    /// locks leaves the session unlocked, which readers see as `Unknown`, rather than stopping
    /// it. `STORAGE_FAILED` when the file can't be created, or another process already holds it.
    pub fn take(path: &Path) -> Result<Self, CrampetError> {
        if let Some(parent) = path.parent() {
            let existed = parent.exists();
            fs::create_dir_all(parent)
                .map_err(|error| failure("create the folder of", path, &error.to_string()))?;
            if !existed {
                debug!(path = %parent.display(), "session folder created");
            }
        }
        let file = OpenOptions::new()
            .read(true)
            .write(true)
            .create(true)
            .truncate(false)
            .open(path)
            .map_err(|error| failure("open", path, &error.to_string()))?;
        match FileExt::try_lock(&file) {
            Ok(()) => Ok(Self { file: Some(file) }),
            Err(TryLockError::WouldBlock) => Err(failure("lock", path, "another process holds it")),
            // `probe` gets the same error, so readers don't take the session for locked.
            Err(TryLockError::Error(_)) => Ok(Self { file: None }),
        }
    }

    /// Lets go of the lock; dropping the lock does too. Does nothing once it has.
    pub fn release(&mut self) {
        if let Some(file) = self.file.take() {
            let _ = FileExt::unlock(&file);
        }
    }

    /// Whether a writer holds the lock at `path`.
    pub fn probe(path: &Path) -> State {
        let file = match File::open(path) {
            Ok(file) => file,
            Err(error) if error.kind() == ErrorKind::NotFound => return State::Unknown,
            Err(_) => return State::Unreadable,
        };
        match FileExt::try_lock_shared(&file) {
            Ok(()) => {
                let _ = FileExt::unlock(&file);
                State::Free
            }
            Err(TryLockError::WouldBlock) => State::Held,
            Err(TryLockError::Error(_)) => State::Unknown,
        }
    }
}

impl Drop for SessionLock {
    fn drop(&mut self) {
        self.release();
    }
}

#[track_caller]
fn failure(action: &str, path: &Path, reason: &str) -> CrampetError {
    CrampetError::new(
        Code::StorageFailed,
        format!(
            "Couldn't {action} the session lock {}: {reason}",
            path.display()
        ),
    )
}
