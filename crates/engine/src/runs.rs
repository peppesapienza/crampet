//! Run sessions (docs/03-domain-model.md, Run session).
//!
//! `start_run` checks what it's asked for and queues the session; the session builds, prepares
//! the device and runs its flows on its own, recording each step in its event log, which `events`
//! streams. Deterministic: no LLM, so no API key is needed (boundary 4).

use std::collections::{BTreeMap, HashMap, HashSet};
use std::path::Path;
use std::sync::Arc;
use std::time::SystemTime;

use crampet_execution::{HealMode, Variables};
use crampet_persistence::lock::State;
use crampet_persistence::{
    EventLog, SessionFolder, SessionLock, SessionStore, SqliteProjectRepository,
    SqliteRunRepository,
};
use crampet_primitives::error::Code;
use crampet_primitives::wire::iso8601;
use crampet_primitives::{CrampetError, RunId, SecretRedaction, SessionId};
use crampet_projects::{Project, ProjectRepository, SecretProvider};
use crampet_secrets::{ProjectSecrets, ProjectVariables};

use crate::Engine;
use crate::contexts::device_spec;
use crate::live_session::{EventStream, LiveSession};
use crate::pipeline::RunPipeline;
use crate::request::{KeepsDriver, RunHandle, RunRequest, SessionFiles};
use crate::session_event::{SessionEntry, SessionEvent, SessionState, SkippedFlow};

impl Engine {
    /// Starts a run of the project's flows that `request` selects, and returns once it's queued.
    /// What it asks for is checked first, so a run that can't start fails here and leaves no
    /// session. Fails with:
    /// - `INVALID_ARGS` for an unknown flow, tag or environment, a flow named by id that can't run
    ///   in the environment, a `${vars.…}` without a value, or no flow to run;
    /// - `CONFIG_INVALID` when `crampet.yaml` pins no device or an invalid one;
    /// - `FLOW_INVALID` when the flows don't read as a set;
    /// - `UNSUPPORTED` for a heal mode other than `off` or a platform Crampet can't run here;
    /// - `STORAGE_FAILED` when the index or the session's log can't be written.
    ///
    /// Needs a Tokio runtime: the session runs as a task of its own.
    #[expect(clippy::too_many_lines, reason = "one step after another, in order")]
    pub async fn start_run(
        &self,
        project: &Project,
        request: RunRequest,
    ) -> Result<RunHandle, CrampetError> {
        if request.heal != HealMode::Off {
            return Err(
                CrampetError::new(Code::Unsupported, "Healing isn't available yet")
                    .with_hint("Run with --heal off"),
            );
        }
        let project = &Self::reload(project)?;
        let keeper = (request.keeps_driver == KeepsDriver::InProcess)
            .then(|| self.kept_drivers().keeper(&project.root));
        // One target per project until Android (ADR-0008): `crampet.yaml` always has one.
        let Some(platform) = project.config.targets.platforms().first().copied() else {
            return Err(CrampetError::new(
                Code::ConfigInvalid,
                "crampet.yaml has no target to run",
            ));
        };
        let target = project.config.targets.target(platform)?;
        self.adapters().on(platform)?;
        let device = device_spec(
            request.device.as_ref(),
            request.locale.as_ref(),
            &project.config.device,
        )?;
        let library = self.library(project).await?;
        let selection = library.selecting(
            &request.flows,
            &request.tags,
            request.environment.as_deref(),
        )?;
        if selection.flows.is_empty() {
            let message = if selection.skipped.is_empty() {
                "The project has no flows"
            } else {
                "None of the selected flows can run in this environment"
            };
            return Err(CrampetError::new(Code::InvalidArguments, message));
        }

        let file = request
            .environment
            .as_deref()
            .map(|name| Self::environment_file(name, project))
            .transpose()?;
        let values = match &file {
            Some(file) => ProjectVariables::new(file.clone(), self.environment()).values()?,
            None => BTreeMap::new(),
        };
        let provider = ProjectSecrets::reading(file, self.environment());
        // Read once: what a step types is the value the log redacts (D43).
        let secrets: BTreeMap<String, String> = provider
            .values()?
            .into_iter()
            .map(|(name, value)| (name, value.into_exposed()))
            .collect();
        let redaction = SecretRedaction::new(&secrets);
        let run = RunId::new();
        let mut merged: HashMap<String, String> = values.into_iter().collect();
        merged.extend(request.variables.clone());
        let known = Arc::new(secrets);
        let variables = Variables::new(
            merged,
            run.to_string(),
            run_timestamp(SystemTime::now()),
            platform,
            move |name: String| {
                let known = Arc::clone(&known);
                let provider = provider.clone();
                async move {
                    match known.get(&name) {
                        Some(value) => Ok(value.clone()),
                        None => provider.secret(&name).await,
                    }
                }
            },
        );
        variables.check(&selection.flows, &library)?;

        // `runs.project_id` refers to the project's row: unlike opening, a run fails without it.
        let index = self.index()?;
        SqliteProjectRepository::new(index.clone())
            .record(project.id(), &project.root, SystemTime::now())
            .await?;

        let id = SessionId::new();
        let store = match &request.artifacts_directory {
            Some(directory) => SessionStore::redirected_to(directory),
            None => SessionStore::new(&self.configuration().store),
        };
        let session = Arc::new(LiveSession::new(
            id,
            store.folder(&id, project.id()),
            redaction.clone(),
        )?);
        session.record(&SessionEvent::state_changed(SessionState::Queued))?;
        session.record(&SessionEvent::RunSelected {
            flows: selection.flows.iter().map(|flow| flow.id.clone()).collect(),
            skipped: selection.skipped.iter().map(SkippedFlow::from).collect(),
        })?;
        // Called flows too: the lint counts a `runFlow` as a check because its flow is linted
        // (O9).
        let reachable = library.reachable(&selection.flows);
        let reached: HashSet<_> = reachable.iter().map(|flow| flow.id.clone()).collect();
        for warning in library.warnings() {
            if reached.contains(&warning.flow_id) {
                session.record(&SessionEvent::Log {
                    level: crate::session_event::LogLevel::Warning,
                    message: warning.to_string(),
                })?;
            }
        }
        self.started().start(Arc::clone(&session));
        tracing::info!(
            session = %id,
            run = %run,
            project = %project.id(),
            flows = selection.flows.len(),
            skipped = selection.skipped.len(),
            "run started"
        );
        tracing::debug!(
            session = %id,
            folder = %session.folder.path().display(),
            environment = request.environment.as_deref(),
            "run session opened"
        );
        let handle = RunHandle {
            session: id,
            run,
            folder: SessionFiles::from(&session.folder),
            flows: selection.flows.iter().map(|flow| flow.id.clone()).collect(),
            skipped: selection.skipped.clone(),
        };
        let pipeline = RunPipeline {
            run,
            project: project.clone(),
            keeper,
            request,
            texts: reachable
                .iter()
                .map(|flow| (flow.id.clone(), flow.yaml()))
                .collect(),
            library,
            flows: selection.flows,
            device,
            app_id: target.app_id().to_owned(),
            variables,
            redaction,
            platform,
            engine: self.clone(),
            runs: Arc::new(SqliteRunRepository::new(index)),
            session,
        };
        // The session outlives `start_run`, which returns as soon as it's started: the caller
        // follows it with `events` and stops it with `cancel`.
        tokio::spawn(pipeline.execute());
        Ok(handle)
    }

    /// The events of a session, from number `seq` (counting from 1). One this engine is running
    /// has those it has recorded, then each one as it's recorded, until the one that ends it.
    /// Any other, one it ran or a past session of the index (`sessions`), is served from its
    /// folder. Ends failing with `INVALID_ARGS` for a session that is neither, and
    /// `STORAGE_FAILED` when its log can't be read.
    pub async fn events(&self, session: &SessionId, seq: u64) -> EventStream {
        let running = self.started().running(session);
        match running {
            Some(running) => running.events(seq),
            None => self.past_events(session, seq).await,
        }
    }

    /// The entries of a session from its folder on disk, from number `seq`: a past session, one
    /// another engine ran, or a copied log, which `events` can't serve. A running session's log
    /// may still grow; follow that one with `events`. `STORAGE_FAILED` when the log can't be read.
    pub fn recorded_events(folder: &Path, seq: u64) -> Result<Vec<SessionEntry>, CrampetError> {
        EventLog::<SessionEvent>::entries(&SessionFolder::new(folder).events(), seq)
    }

    /// Whether a process is writing the log in `folder` right now: the lock of its session is
    /// held. A log that isn't being written and has no terminal entry is one whose process died.
    pub fn is_writing(folder: &Path) -> bool {
        SessionLock::probe(&SessionFolder::new(folder).lock()) == State::Held
    }

    /// Stops a session and returns once it has ended `cancelled`, its driver and every process it
    /// started stopped. Except a driver the background service is still starting: the service stops
    /// it, and the next session waits for that. Does nothing for a session that has ended or that
    /// this engine didn't start.
    pub async fn cancel(&self, session: &SessionId) {
        let running = self.started().running(session);
        if let Some(running) = running {
            running.request_cancel();
            running.wait_until_ended().await;
        }
    }

    /// Cancels every session this engine is running, runs and authoring alike, and returns once
    /// each has ended as `cancel` ends it, and every driver kept for a next run has stopped: what
    /// the app does before it quits.
    pub async fn shutdown(&self) {
        let running = self.started().all_running();
        for session in &running {
            session.request_cancel();
        }
        for session in &running {
            session.wait_until_ended().await;
        }
        self.kept_drivers().let_go(None);
        self.kept_drivers().stopped().await;
    }
}

/// `${run.timestamp}`: `20261017T091200Z`, UTC, to the second, without separators so it fits in
/// an email address or a name.
pub(crate) fn run_timestamp(now: SystemTime) -> String {
    iso8601::format(now).replace(['-', ':'], "")
}
