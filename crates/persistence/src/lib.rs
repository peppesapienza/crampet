//! Persistence (docs/02-architecture.md §5): a checkout's `.crampet` folder (`ProjectFolder`),
//! its flow files, the machine's store with `crampet.sqlite` (`IndexStore`) and the sessions'
//! folders: NDJSON event logs, evidence, traces and locks. Flow files and event logs stay the
//! source of truth; the index is rebuildable (D37). The formats are contracts (13 §2): what the
//! Swift build wrote still opens.

mod flow_files;
pub mod index;
mod project_folder;
pub mod sessions;
pub mod store;

use std::fs;
use std::io::Write;
use std::path::Path;

pub use flow_files::{FlowFiles, Replaced};
pub use index::{IndexStore, SqliteHealRepository, SqliteProjectRepository, SqliteRunRepository};
pub use project_folder::ProjectFolder;
pub use sessions::event_log::{self, EventLog, LoggedEvent};
pub use sessions::lock::{self, SessionLock};
pub use sessions::{Artifact, FrameTrack, SessionFolder, SessionStore, TrackedFrame};

/// Writes `data` to `path` through a file beside it, renamed over it, so a reader sees the old
/// file or the new one, never part of it (Foundation's `.atomic`).
pub(crate) fn write_atomically(path: &Path, data: &[u8]) -> std::io::Result<()> {
    let name = path
        .file_name()
        .map_or_else(String::new, |name| name.to_string_lossy().into_owned());
    let temporary = path.with_file_name(format!(".{name}.{}.tmp", std::process::id()));
    let written = fs::File::create(&temporary).and_then(|mut file| {
        file.write_all(data)?;
        file.sync_all()
    });
    match written.and_then(|()| fs::rename(&temporary, path)) {
        Ok(()) => Ok(()),
        Err(error) => {
            let _ = fs::remove_file(&temporary);
            Err(error)
        }
    }
}
