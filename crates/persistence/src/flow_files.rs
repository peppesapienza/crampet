//! A project's flow files.

use std::collections::BTreeMap;
use std::fs;
use std::future::Future;
use std::path::{Path, PathBuf};

use crampet_flows::{Flow, FlowLibrary, FlowRepository};
use crampet_primitives::CrampetError;
use crampet_primitives::error::Code;

use crate::write_atomically;

/// A project's flow files, `.crampet/flows/**/*.flow.yaml`: the `FlowRepository` on disk. Files
/// are the source of truth for flow content (docs/02-architecture.md §5), so every call reads
/// them afresh; a run loads the library once and keeps it.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct FlowFiles {
    /// The project's `.crampet/flows` folder. It may not exist yet: then there are no flows, and
    /// saving creates it.
    pub directory: PathBuf,
}

impl FlowFiles {
    pub fn new(directory: impl Into<PathBuf>) -> Self {
        Self {
            directory: directory.into(),
        }
    }

    /// Each flow file's text, by its path under `directory` (with `/` on every OS).
    fn read(&self) -> Result<BTreeMap<String, String>, CrampetError> {
        if !self.directory.exists() {
            return Ok(BTreeMap::new());
        }
        let paths = self.paths().map_err(|error| {
            CrampetError::new(
                Code::Internal,
                format!(
                    "Couldn't list the flows in {}: {error}",
                    self.directory.display()
                ),
            )
        })?;
        let mut files = BTreeMap::new();
        for path in paths {
            let text = fs::read_to_string(self.file(&path)).map_err(|error| {
                CrampetError::new(
                    Code::FlowInvalid,
                    format!("{path}: couldn't read it: {error}"),
                )
            })?;
            files.insert(path, text);
        }
        Ok(files)
    }

    /// Each flow file's path under `directory` (with `/` on every OS).
    fn paths(&self) -> std::io::Result<Vec<String>> {
        let mut paths = Vec::new();
        list(&self.directory, "", &mut paths)?;
        paths.retain(|path| path.ends_with(Flow::FILE_EXTENSION));
        Ok(paths)
    }

    /// The flow files there are now.
    pub(crate) fn files(&self) -> std::io::Result<Vec<PathBuf>> {
        if !self.directory.exists() {
            return Ok(Vec::new());
        }
        Ok(self.paths()?.iter().map(|path| self.file(path)).collect())
    }

    fn file(&self, path: &str) -> PathBuf {
        path.split('/')
            .fold(self.directory.clone(), |folder, part| folder.join(part))
    }
}

impl FlowRepository for FlowFiles {
    fn library(&self) -> impl Future<Output = Result<FlowLibrary, CrampetError>> + Send {
        std::future::ready(
            self.read()
                .and_then(|files| FlowLibrary::from_files(&files)),
        )
    }

    async fn save(&self, flow: &Flow) -> Result<(), CrampetError> {
        let (_, path) = self.library().await?.saving(flow.clone())?;
        let file = self.file(&path);
        file.parent()
            .map_or(Ok(()), fs::create_dir_all)
            .and_then(|()| write_atomically(&file, flow.yaml().as_bytes()))
            .map_err(|error| {
                CrampetError::new(Code::Internal, format!("Couldn't write {path}: {error}"))
            })
    }
}

/// Every path under `folder`, folders included, `prefix` before them.
fn list(folder: &Path, prefix: &str, paths: &mut Vec<String>) -> std::io::Result<()> {
    for entry in fs::read_dir(folder)? {
        let entry = entry?;
        let path = format!("{prefix}{}", entry.file_name().to_string_lossy());
        if entry.file_type()?.is_dir() {
            list(&entry.path(), &format!("{path}/"), paths)?;
        }
        paths.push(path);
    }
    Ok(())
}
