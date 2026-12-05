//! A run's evidence in a session's `artifacts/` (D30).

use std::fs;
use std::path::{Path, PathBuf};

use crampet_device::Snapshot;
use crampet_execution::{EvidenceContents, EvidenceFile};
use crampet_primitives::CrampetError;
use crampet_primitives::error::Code;

use super::SessionFolder;
use super::snapshot_file::SnapshotFile;
use crate::write_atomically;

/// A file in `artifacts/`, by its path there and its size.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct Artifact {
    /// `auth.login/004-s1~s3.png`, or `driver.log`, with `/` on every OS.
    pub path: String,
    pub bytes: u64,
}

impl SessionFolder {
    /// Writes `files` into `artifacts/` under their D30 names (`RunResult::evidence_files`):
    /// snapshots one element per line (D65), screenshots as they are, crash reports copied; an
    /// existing file is replaced. Snapshots come redacted from the runner (D26, boundary 7).
    /// `INVALID_ARGS` for a path outside `artifacts/`; `STORAGE_FAILED` when a file can't be
    /// written.
    pub fn write_evidence(&self, files: &[EvidenceFile]) -> Result<(), CrampetError> {
        for file in files {
            let destination = self.artifact(&file.path)?;
            let written = (|| -> Result<(), String> {
                if let Some(parent) = destination.parent() {
                    fs::create_dir_all(parent).map_err(|error| error.to_string())?;
                }
                match &file.contents {
                    EvidenceContents::Snapshot(snapshot) => {
                        let data = SnapshotFile::data(snapshot).map_err(|e| e.to_string())?;
                        write_atomically(&destination, &data).map_err(|e| e.to_string())
                    }
                    EvidenceContents::Png(data) => {
                        write_atomically(&destination, data).map_err(|e| e.to_string())
                    }
                    EvidenceContents::Copy(source) => {
                        if destination.exists() {
                            fs::remove_file(&destination).map_err(|e| e.to_string())?;
                        }
                        fs::copy(source, &destination)
                            .map(|_| ())
                            .map_err(|e| e.to_string())
                    }
                }
            })();
            written.map_err(|error| {
                CrampetError::new(
                    Code::StorageFailed,
                    format!("Couldn't write the evidence {}: {error}", file.path),
                )
            })?;
        }
        Ok(())
    }

    /// Writes `data` as the file at `path` in `artifacts/`, replacing one there.
    /// `INVALID_ARGS` for a path outside `artifacts/`; `STORAGE_FAILED` when it can't be written.
    pub fn write_artifact(&self, data: &[u8], path: &str) -> Result<(), CrampetError> {
        let destination = self.artifact(path)?;
        destination
            .parent()
            .map_or(Ok(()), fs::create_dir_all)
            .and_then(|()| write_atomically(&destination, data))
            .map_err(|error| {
                CrampetError::new(
                    Code::StorageFailed,
                    format!("Couldn't write the evidence {path}: {error}"),
                )
            })
    }

    /// Every file in `artifacts/`, sorted by path, so a flow's files come in run order (D30).
    /// None when the folder doesn't exist yet: a session writes it once it has evidence.
    /// `STORAGE_FAILED` when a folder in it can't be read: a flow's evidence mustn't go missing
    /// without a word.
    pub fn artifact_files(&self) -> Result<Vec<Artifact>, CrampetError> {
        let root = self.artifacts();
        if !root.exists() {
            return Ok(Vec::new());
        }
        let mut files = Vec::new();
        collect(&root, "", &mut files).map_err(|error| {
            CrampetError::new(
                Code::StorageFailed,
                format!("Couldn't read the evidence in {}: {error}", root.display()),
            )
        })?;
        files.sort_by(|a, b| a.path.cmp(&b.path));
        Ok(files)
    }

    /// The snapshot `write_evidence` wrote at `path`. A nested tree written before D65 isn't
    /// read. `STORAGE_FAILED` when it can't be read or isn't a snapshot.
    pub fn snapshot(path: &Path) -> Result<Snapshot, CrampetError> {
        let read = fs::read(path)
            .map_err(|error| error.to_string())
            .and_then(|data| {
                serde_json::from_slice::<SnapshotFile>(&data).map_err(|error| error.to_string())
            })
            .and_then(SnapshotFile::snapshot);
        read.map_err(|error| {
            let name = path
                .file_name()
                .map_or_else(String::new, |name| name.to_string_lossy().into_owned());
            CrampetError::new(
                Code::StorageFailed,
                format!("Couldn't read the snapshot {name}: {error}"),
            )
        })
    }

    /// The file at `path` in `artifacts/`, which it mustn't leave.
    fn artifact(&self, path: &str) -> Result<PathBuf, CrampetError> {
        let components: Vec<&str> = path.split('/').collect();
        if components
            .iter()
            .any(|component| ["", ".", ".."].contains(component))
        {
            return Err(CrampetError::new(
                Code::InvalidArguments,
                format!("`{path}` isn't a path inside a session's artifacts"),
            ));
        }
        Ok(components
            .into_iter()
            .fold(self.artifacts(), |folder, component| folder.join(component)))
    }
}

/// The regular files under `folder`, `prefix` before their names; hidden files and folders, and
/// links, are skipped.
fn collect(folder: &Path, prefix: &str, files: &mut Vec<Artifact>) -> std::io::Result<()> {
    for entry in fs::read_dir(folder)? {
        let entry = entry?;
        let name = entry.file_name().to_string_lossy().into_owned();
        if name.starts_with('.') {
            continue;
        }
        let path = format!("{prefix}{name}");
        // Links are neither, as Foundation's enumerator sees them.
        let kind = entry.file_type()?;
        if kind.is_dir() {
            collect(&entry.path(), &format!("{path}/"), files)?;
        } else if kind.is_file() {
            files.push(Artifact {
                path,
                bytes: entry.metadata()?.len(),
            });
        }
    }
    Ok(())
}
