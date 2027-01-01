//! A session's evidence files, where its folder is, and the last green
//! run's evidence that triage and the app's Evidence tab compare a failure with.

use std::path::{Path, PathBuf};
use std::time::SystemTime;

use crampet_device::Snapshot;
use crampet_execution::{EvidenceFormat, EvidenceName, RunRepository, RunResultStatus, StepPath};
use crampet_healing::HealRepository;
use crampet_persistence::{FrameTrack, SessionFolder, SessionStore, SqliteRunRepository};
use crampet_primitives::{CrampetError, FlowId, RunId, SessionId};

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

/// One line of a session's frame track (docs/08-interfaces.md §3.1): the picture the screen
/// showed from `at` on, which replay plays (D81).
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct SessionFrame {
    /// When the picture was captured, to the millisecond, by the event log's clock.
    pub at: SystemTime,
    /// The JPEG; several lines name the same one while nothing moves.
    pub file: PathBuf,
    pub width: u32,
    pub height: u32,
    /// The log entry this line was taken for: a step's start or end.
    pub seq: Option<u64>,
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
                // The session's replay, not evidence of a flow: hundreds of pictures.
                .filter(|artifact| !FrameTrack::holds(&artifact.path))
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

    /// `session`'s frame track, by capture time: empty for a session that recorded none (frames
    /// came with #135, and authoring sessions keep none). `INVALID_ARGS` for a session this
    /// engine and the index don't know; `STORAGE_FAILED` when the track can't be read.
    pub async fn frame_track(
        &self,
        session: &SessionId,
    ) -> Result<Vec<SessionFrame>, CrampetError> {
        Self::recorded_frame_track(self.folder_of(session).await?.path())
    }

    /// The frame track in a session folder Engine needn't know, as `recorded_events` reads its
    /// log: a copied folder, or a recorded fixture. A line naming a file outside the folder's
    /// artifacts (`..`, a root, a drive) is dropped: a copied folder is anyone's.
    pub fn recorded_frame_track(folder: &Path) -> Result<Vec<SessionFrame>, CrampetError> {
        let folder = SessionFolder::new(folder);
        let artifacts = folder.artifacts();
        Ok(folder
            .frames()?
            .into_iter()
            .filter_map(|frame| {
                Some(SessionFrame {
                    at: frame.at,
                    file: artifact(&artifacts, &frame.file)?,
                    width: frame.width,
                    height: frame.height,
                    seq: frame.seq,
                })
            })
            .collect())
    }

    /// The evidence in a session folder Engine needn't know, as `recorded_events` reads its log.
    /// `STORAGE_FAILED` when the folder can't be read.
    pub fn recorded_evidence(folder: &Path) -> Result<SessionEvidence, CrampetError> {
        SessionEvidence::of(&SessionFolder::new(folder))
    }

    /// A snapshot a run wrote as evidence (`.snapshot.json`), secrets already redacted (D26).
    /// `STORAGE_FAILED` when it can't be read or isn't a snapshot.
    pub fn snapshot(file: &Path) -> Result<Snapshot, CrampetError> {
        SessionFolder::snapshot(file)
    }

    /// The snapshot of `step` of `flow` in the project's last run that passed the flow before
    /// `session`'s started, `session` being the one whose failure is compared; `None` when none
    /// did, or that run's folder lacks the file. A step is found by its path, not its position,
    /// which moves when steps are added before it. `INVALID_ARGS` for a session the index doesn't
    /// know; `STORAGE_FAILED` when the index or a folder can't be read.
    pub async fn last_green_evidence(
        &self,
        flow: &FlowId,
        step: &StepPath,
        session: &SessionId,
    ) -> Result<Option<LastGreenEvidence>, CrampetError> {
        let repository = SqliteRunRepository::new(self.index()?);
        let Some(failing) = repository.run_in_session(session).await? else {
            return Err(unknown_session(session));
        };
        // The compared run's own result can carry its start time on a coarse clock: skip it.
        let Some(result) = repository
            .history(
                flow,
                &failing.project_id,
                Some(RunResultStatus::Passed),
                Some(failing.started_at),
                2,
            )
            .await?
            .into_iter()
            .find(|result| result.run_id != failing.id)
        else {
            return Ok(None);
        };
        let Some(run) = repository.run(&result.run_id).await? else {
            return Ok(None);
        };
        let folder =
            SessionStore::new(&self.configuration().store).folder(&run.session_id, &run.project_id);
        // The flow passed on its last attempt, when it was retried.
        let snapshot = SessionEvidence::of(&folder)?
            .files
            .into_iter()
            .filter_map(|file| {
                let name = EvidenceName::new(&file.path)?;
                (name.flow_id == *flow
                    && name.step.as_ref() == Some(step)
                    && name.format == EvidenceFormat::Snapshot)
                    .then_some((file, name.attempt))
            })
            .max_by_key(|(_, attempt)| *attempt)
            .map(|(file, _)| file);
        Ok(snapshot.map(|snapshot| LastGreenEvidence {
            run: run.id,
            session: run.session_id,
            finished_at: result.finished_at,
            snapshot,
        }))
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
        let run = SqliteRunRepository::new(self.index()?)
            .run_in_session(session)
            .await?;
        let project = match run {
            Some(run) => run.project_id,
            None => {
                self.heal_repository()?
                    .heal(session)
                    .await?
                    .ok_or_else(|| unknown_session(session))?
                    .project_id
            }
        };
        Ok(SessionStore::new(&self.configuration().store).folder(session, &project))
    }
}

/// `file`, a `/`-separated path relative to `artifacts`, inside it; `None` when it would leave it.
fn artifact(artifacts: &Path, file: &str) -> Option<PathBuf> {
    file.split('/')
        .try_fold(artifacts.to_path_buf(), |path, part| {
            let plain = !matches!(part, "" | "." | "..") && !part.contains(['\\', ':']);
            plain.then(|| path.join(part))
        })
}
