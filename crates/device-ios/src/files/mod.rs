//! File helpers the build and the driver cache share: an exclusive lock, a content hash, and
//! reading folders and property lists.

mod lock;

use std::path::{Path, PathBuf};
use std::time::SystemTime;

use crampet_primitives::CrampetError;
use crampet_primitives::error::Code;
use sha2::{Digest, Sha256};

pub(crate) use lock::{with_exclusive_lock, with_exclusive_lock_if_free};

/// The first 16 hex digits of a digest: enough to tell builds and checkouts apart.
pub(crate) const SHORT_HEX_LENGTH: usize = 16;

/// The user's home folder; empty when there is none, so paths below it are relative.
pub(crate) fn home() -> PathBuf {
    directories::BaseDirs::new().map_or_else(PathBuf::new, |base| base.home_dir().to_path_buf())
}

/// Lowercase hex, as `shasum` prints a digest.
pub(crate) fn hex(bytes: &[u8]) -> String {
    use std::fmt::Write;
    bytes.iter().fold(String::new(), |mut text, byte| {
        let _ = write!(text, "{byte:02x}");
        text
    })
}

pub(crate) fn short_hex(bytes: &[u8]) -> String {
    hex(bytes)[..SHORT_HEX_LENGTH].to_owned()
}

pub(crate) fn sha256(bytes: &[u8]) -> [u8; 32] {
    Sha256::digest(bytes).into()
}

/// SHA-256 over each path, relative to `folder`, and that file's bytes, in path order: the files a
/// build reads or makes, as one value (`DriverBuild`'s key, an app's fingerprint). `BUILD_FAILED`
/// when a file can't be read.
pub(crate) fn content_hash(
    folder: &Path,
    relative_paths: &[String],
) -> Result<[u8; 32], CrampetError> {
    let mut sorted: Vec<&String> = relative_paths.iter().collect();
    sorted.sort();
    let mut hasher = Sha256::new();
    for file in sorted {
        hasher.update(file.as_bytes());
        hasher.update([0]);
        let bytes = std::fs::read(folder.join(file)).map_err(|error| {
            CrampetError::new(
                Code::BuildFailed,
                format!("Can't read `{file}` in `{}`: {error}", folder.display()),
            )
        })?;
        hasher.update(&bytes);
        hasher.update([0]);
    }
    Ok(hasher.finalize().into())
}

pub(crate) fn modification_date(path: &Path) -> Option<SystemTime> {
    std::fs::metadata(path).and_then(|m| m.modified()).ok()
}

/// The names of what `folder` holds; empty when it can't be read.
pub(crate) fn entry_names(folder: &Path) -> Vec<String> {
    std::fs::read_dir(folder).map_or_else(
        |_| Vec::new(),
        |entries| {
            entries
                .filter_map(Result::ok)
                .map(|entry| entry.file_name().to_string_lossy().into_owned())
                .collect()
        },
    )
}

/// The first `.xctestrun` in `folder` by name.
pub(crate) fn xctestrun_file(folder: &Path) -> Option<PathBuf> {
    let mut names: Vec<String> = entry_names(folder)
        .into_iter()
        .filter(|name| name.ends_with(".xctestrun"))
        .collect();
    names.sort();
    names.first().map(|name| folder.join(name))
}

/// A string at `key` in the top-level dictionary of the property list `file` (XML or binary);
/// `None` when it can't be read as one.
pub(crate) fn property_list_string(file: &Path, key: &str) -> Option<String> {
    let value = plist::Value::from_file(file).ok()?;
    value
        .as_dictionary()?
        .get(key)?
        .as_string()
        .map(str::to_owned)
}

/// Removes a file or a folder and what it holds, whichever `path` is.
pub(crate) fn remove_item(path: &Path) -> std::io::Result<()> {
    if std::fs::symlink_metadata(path)?.is_dir() {
        std::fs::remove_dir_all(path)
    } else {
        std::fs::remove_file(path)
    }
}

/// Copies `source`, a file or a folder, to `destination`, which must not exist. `fs::copy`
/// clones each file on APFS, as Swift's `clonefile` did for the whole bundle; symlinks are copied
/// as links.
pub(crate) fn copy_item(source: &Path, destination: &Path) -> std::io::Result<()> {
    let metadata = std::fs::symlink_metadata(source)?;
    if metadata.file_type().is_symlink() {
        std::os::unix::fs::symlink(std::fs::read_link(source)?, destination)
    } else if metadata.is_dir() {
        std::fs::create_dir(destination)?;
        std::fs::set_permissions(destination, metadata.permissions())?;
        for entry in std::fs::read_dir(source)? {
            let entry = entry?;
            copy_item(&entry.path(), &destination.join(entry.file_name()))?;
        }
        Ok(())
    } else {
        std::fs::copy(source, destination).map(drop)
    }
}

/// Runs file work that can take seconds (deleting a `DerivedData`, hashing a large app) on
/// tokio's blocking pool, not on a runtime worker it would stall.
pub(crate) async fn blocking<T: Send + 'static>(work: impl FnOnce() -> T + Send + 'static) -> T {
    match tokio::task::spawn_blocking(work).await {
        Ok(value) => value,
        Err(error) => std::panic::resume_unwind(error.into_panic()),
    }
}

#[cfg(test)]
mod tests;
