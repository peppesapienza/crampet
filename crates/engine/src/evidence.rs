//! `Engine+Evidence.swift`: a session's evidence files, where its folder is, and the last green
//! run's evidence that triage and the app's Evidence tab compare a failure with.

use std::path::{Path, PathBuf};
use std::time::SystemTime;

use crampet_device::Snapshot;
use crampet_execution::RunRepository;
use crampet_persistence::{SessionFolder, SessionStore, SqliteRunRepository};
use crampet_primitives::{CrampetError, RunId, SessionId};

use crate::Engine;
use crate::sessions::unknown_session;
use crate::started::Entry;

/// The evidence a session has written so far, as paths under its `artifacts/`.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct SessionEvidence {
    pub files: Vec<EvidenceFile>,
}

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct EvidenceFile {
    /// `auth.login/004-s1~s3.png`, or `driver.log`, with `/` on every OS.
    pub path: String,
    pub bytes: u64,
    pub file: PathBuf,
}

/// The same step's evidence in the flow's last passing run: what triage compares a failure with
/// (07-healing).
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct LastGreenEvidence {
    pub run: RunId,
    pub session: SessionId,
    pub finished_at: SystemTime,
    /// The step's snapshot in that run.
    pub snapshot: EvidenceFile,
}

impl SessionEvidence {
    fn of(folder: &SessionFolder) -> Result<Self, CrampetError> {
        let artifacts = folder.artifacts();
        Ok(Self {
            files: folder
                .artifact_files()?
                .into_iter()
                .map(|artifact| EvidenceFile {
                    file: artifacts.join(&artifact.path),
                    path: artifact.path,
                    bytes: artifact.bytes,
                })
                .collect(),
        })
    }
}

impl Engine {
    /// The evidence `session` has written so far: one this engine runs, or a past one of the
    /// index. A flow's files are written when it finishes. `INVALID_ARGS` for a session neither
    /// knows; `STORAGE_FAILED` when its folder or the index can't be read.
    pub async fn evidence(&self, session: &SessionId) -> Result<SessionEvidence, CrampetError> {
        SessionEvidence::of(&self.folder_of(session).await?)
    }

    /// A snapshot a run wrote as evidence (`.snapshot.json`), secrets already redacted (D26).
    /// `STORAGE_FAILED` when it can't be read or isn't a snapshot.
    pub fn snapshot(file: &Path) -> Result<Snapshot, CrampetError> {
        SessionFolder::snapshot(file)
    }

    /// The folder of a session this engine started, else of one the index knows.
    pub(crate) async fn folder_of(
        &self,
        session: &SessionId,
    ) -> Result<SessionFolder, CrampetError> {
        let entry = self.started().get(session);
        match entry {
            Some(Entry::Running(running)) => Ok(running.folder.clone()),
            Some(Entry::Ended(folder)) => Ok(folder),
            None => self.indexed_folder(session).await,
        }
    }

    /// The folder of a session the index knows; `INVALID_ARGS` for one it doesn't.
    pub(crate) async fn indexed_folder(
        &self,
        session: &SessionId,
    ) -> Result<SessionFolder, CrampetError> {
        let Some(run) = SqliteRunRepository::new(self.index()?)
            .run_in_session(session)
            .await?
        else {
            return Err(unknown_session(session));
        };
        Ok(SessionStore::new(&self.configuration().store).folder(session, &run.project_id))
    }
}
