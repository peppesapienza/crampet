use std::fs::{File, OpenOptions, TryLockError};
use std::future::Future;
use std::os::unix::fs::MetadataExt;
use std::path::Path;
use std::time::Duration;

use crampet_primitives::CrampetError;
use crampet_primitives::error::Code;

/// Runs `body` holding an exclusive `flock(2)` on `file`, created if needed, waiting while
/// another process (the app, the CLI) or task holds it. The kernel drops the lock if the process
/// dies, so a crash never leaves it held. The wait polls, so dropping the future stops waiting.
///
/// `body` may remove the file: a lock taken on a file since removed or replaced is dropped and
/// retaken on the one that's there, so two holders never share a lock on a nameless file.
/// `INTERNAL` when the file or its folder can't be created or locked.
pub(crate) async fn with_exclusive_lock<T, F>(
    file: &Path,
    body: impl FnOnce() -> F,
) -> Result<T, CrampetError>
where
    F: Future<Output = Result<T, CrampetError>>,
{
    match locked(file, true, body).await? {
        Some(value) => Ok(value),
        None => unreachable!("a waiting lock always runs its body"),
    }
}

/// Like `with_exclusive_lock`, but gives up, returning `None` without running `body`, when
/// someone holds the lock.
pub(crate) async fn with_exclusive_lock_if_free<T, F>(
    file: &Path,
    body: impl FnOnce() -> F,
) -> Result<Option<T>, CrampetError>
where
    F: Future<Output = Result<T, CrampetError>>,
{
    locked(file, false, body).await
}

async fn locked<T, F>(
    file: &Path,
    waiting: bool,
    body: impl FnOnce() -> F,
) -> Result<Option<T>, CrampetError>
where
    F: Future<Output = Result<T, CrampetError>>,
{
    loop {
        let opened = open_lock_file(file)?;
        if !try_lock(&opened, file)? {
            if !waiting {
                return Ok(None);
            }
            drop(opened);
            tokio::time::sleep(Duration::from_millis(50)).await;
            continue;
        }
        if is_file(&opened, file) {
            let value = body().await;
            let _ = opened.unlock();
            return value.map(Some);
        }
        let _ = opened.unlock();
    }
}

/// Opens `file` for locking, created if needed with its folder, and its contents as they are.
pub(crate) fn open_lock_file(file: &Path) -> Result<File, CrampetError> {
    if let Some(folder) = file.parent() {
        std::fs::create_dir_all(folder).map_err(|error| {
            CrampetError::new(
                Code::Internal,
                format!(
                    "Can't create the folder of the lock `{}`: {error}",
                    file.display()
                ),
            )
        })?;
    }
    OpenOptions::new()
        .read(true)
        .write(true)
        .create(true)
        .truncate(false)
        .open(file)
        .map_err(|error| {
            CrampetError::new(
                Code::Internal,
                format!("Can't open the lock `{}`: {error}", file.display()),
            )
        })
}

/// Whether the exclusive `flock(2)` on `opened`, the file at `path`, was free and is now ours.
pub(crate) fn try_lock(opened: &File, path: &Path) -> Result<bool, CrampetError> {
    match opened.try_lock() {
        Ok(()) => Ok(true),
        Err(TryLockError::WouldBlock) => Ok(false),
        Err(TryLockError::Error(error)) => Err(CrampetError::new(
            Code::Internal,
            format!("Can't lock `{}`: {error}", path.display()),
        )),
    }
}

/// Whether `path` still names the file `opened` is.
fn is_file(opened: &File, path: &Path) -> bool {
    match (opened.metadata(), std::fs::metadata(path)) {
        (Ok(opened), Ok(named)) => opened.ino() == named.ino() && opened.dev() == named.dev(),
        _ => false,
    }
}
