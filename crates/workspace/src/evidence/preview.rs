use std::collections::HashMap;
use std::path::{Path, PathBuf};

use async_trait::async_trait;
use crampet_device::Snapshot;
use crampet_engine::{Engine, EvidenceFile, LastGreenEvidence, SessionEvidence};

use crampet_execution::StepPath;
use crampet_primitives::error::Code;
use crampet_primitives::{CrampetError, FlowId, SessionId};

use super::EvidenceReading;

/// Evidence held in memory, for previews and tests: files by path, the snapshots they hold and a
/// last green run. A file it has no snapshot for doesn't read.
#[derive(Debug, Clone)]
pub struct PreviewEvidence {
    files: Vec<EvidenceFile>,
    snapshots: HashMap<String, Snapshot>,
    green: Option<LastGreenEvidence>,
}

impl PreviewEvidence {
    /// `files` are paths under `artifacts/` with their sizes; `snapshots` are by path, those
    /// under `artifacts/` and the last green run's.
    pub fn new(
        folder: &Path,
        files: &[(&str, u64)],
        snapshots: HashMap<String, Snapshot>,
        last_green: Option<LastGreenEvidence>,
    ) -> Self {
        let files = files
            .iter()
            .map(|(path, bytes)| EvidenceFile {
                path: (*path).to_owned(),
                bytes: *bytes,
                file: artifact(folder, path),
            })
            .collect();
        Self {
            files,
            snapshots,
            green: last_green,
        }
    }
}

/// `artifacts/<path>` under `folder`, each `/`-separated part its own component.
fn artifact(folder: &Path, path: &str) -> PathBuf {
    path.split('/')
        .fold(folder.join("artifacts"), |file, part| file.join(part))
}

#[async_trait]
impl EvidenceReading for PreviewEvidence {
    async fn evidence(&self, _session: &SessionId) -> Result<SessionEvidence, CrampetError> {
        Ok(SessionEvidence {
            files: self.files.clone(),
        })
    }

    async fn snapshot(&self, file: &Path) -> Result<Snapshot, CrampetError> {
        self.snapshots
            .iter()
            .find(|(path, _)| file.ends_with(Path::new(path.as_str())))
            .map(|(_, snapshot)| snapshot.clone())
            .ok_or_else(|| {
                CrampetError::new(
                    Code::StorageFailed,
                    format!("No snapshot at {}", file.display()),
                )
            })
    }

    async fn last_green_evidence(
        &self,
        flow: &FlowId,
        _step: &StepPath,
        _session: &SessionId,
    ) -> Result<Option<LastGreenEvidence>, CrampetError> {
        Ok(self
            .green
            .clone()
            .filter(|green| green.snapshot.path.starts_with(&format!("{flow}/"))))
    }
}

/// Recorded session folders' evidence by session id, read as Engine reads a session's: for
/// previews and tests over `fixtures/recordings`. They have no history, so no last green run.
#[derive(Debug, Clone, Default)]
pub struct RecordedEvidence {
    folders: HashMap<SessionId, PathBuf>,
}

impl RecordedEvidence {
    pub fn new(folders: HashMap<SessionId, PathBuf>) -> Self {
        Self { folders }
    }
}

#[async_trait]
impl EvidenceReading for RecordedEvidence {
    async fn evidence(&self, session: &SessionId) -> Result<SessionEvidence, CrampetError> {
        let folder = self
            .folders
            .get(session)
            .ok_or_else(|| crate::sessions::unknown_session(session))?;
        Engine::recorded_evidence(folder)
    }

    async fn snapshot(&self, file: &Path) -> Result<Snapshot, CrampetError> {
        Engine::snapshot(file)
    }

    async fn last_green_evidence(
        &self,
        _flow: &FlowId,
        _step: &StepPath,
        _session: &SessionId,
    ) -> Result<Option<LastGreenEvidence>, CrampetError> {
        Ok(None)
    }
}
