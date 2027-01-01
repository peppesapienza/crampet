//! Heal sessions (docs/03-domain-model.md, Heal session; ADR-0021). `heal_requests` says what a
//! finished run has to heal, and `start_heal` checks one of those and starts its session, which
//! goes on by itself (`HealPipeline`). It's followed with `events` and stopped with `cancel`, as a
//! run is. No flow file is written: a session ends with a proposal at most (boundary 5).
//! `promote_fallbacks` makes the proposals that need no session at work.

mod failures;
mod promotion;
pub(crate) mod proposals;

use std::collections::BTreeMap;
use std::sync::Arc;
use std::time::SystemTime;

use crampet_device::{DeviceId, DeviceLocale};
use crampet_execution::{HealMode, Run, RunRepository, RunStatus};
use crampet_flows::FlowLibrary;
use crampet_healing::{Cause, HealRecord, HealRepository, HealSession, Origin, causes};
use crampet_persistence::{SessionFolder, SessionStore, SqliteRunRepository};
use crampet_primitives::error::Code;
use crampet_primitives::{CrampetError, RunId, SessionId};
use crampet_projects::Project;

use self::failures::RunRecord;
use crate::Engine;
use crate::contexts::device_spec;
use crate::environments::SessionValues;
use crate::heal_pipeline::{HealPipeline, Secrets};
use crate::live_session::LiveSession;
use crate::request::{KeepsDriver, SessionFiles};

/// One cause of a run's failures, and what reproducing it needs. `Engine::heal_requests` fills in
/// what the run recorded; the caller sets the rest as it would for the run.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HealRequest {
    pub run: RunId,
    pub cause: Cause,
    /// The run's environment (D41).
    pub environment: Option<String>,
    /// `--var NAME=value`: the run doesn't record them.
    pub variables: BTreeMap<String, String>,
    /// The run's locale.
    pub locale: Option<DeviceLocale>,
    /// A simulator to run on, by id, instead of the model `crampet.yaml` names.
    pub device: Option<DeviceId>,
    pub keeps_driver: KeepsDriver,
}

/// A heal session that has started: what `start_heal` returns. Its progress and end are the
/// session's events (`Engine::events`), and the session's id is its proposal's.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HealHandle {
    pub session: SessionId,
    pub folder: SessionFiles,
}

impl Engine {
    /// What the finished run `run` of `project` has to heal: a request per cause, in the order the
    /// flows ran, none when no flow failed. `INVALID_ARGS` for a run the index doesn't have, of
    /// another project or still running; `STORAGE_FAILED` when its folder can't be read, which
    /// one given `--artifacts-dir` can be only by the engine that ran it.
    pub async fn heal_requests(
        &self,
        project: &Project,
        run: &RunId,
    ) -> Result<Vec<HealRequest>, CrampetError> {
        let project = &Self::reload(project)?;
        let Some(platform) = project.config.targets.platforms().first().copied() else {
            return Err(no_target());
        };
        let app_id = project.config.targets.target(platform)?.app_id().to_owned();
        let (run, folder) = self.finished_run(project, run).await?;
        let record = RunRecord::read(&folder, &app_id)?;
        Ok(causes(&record.results)
            .into_iter()
            .map(|cause| HealRequest {
                run: run.id,
                cause,
                environment: run.setup.environment.clone(),
                variables: BTreeMap::new(),
                locale: Some(run.setup.locale.clone()),
                device: None,
                keeps_driver: KeepsDriver::No,
            })
            .collect())
    }

    /// The heals to start on their own once `run` is over: none when its heal mode is `off`, or
    /// when someone cancelled it. Fails as `heal_requests` does.
    pub async fn automatic_heal_requests(
        &self,
        project: &Project,
        run: &RunId,
    ) -> Result<Vec<HealRequest>, CrampetError> {
        let project = &Self::reload(project)?;
        let (run, _) = self.finished_run(project, run).await?;
        if run.setup.heal_mode == HealMode::Off || run.status == RunStatus::Cancelled {
            return Ok(Vec::new());
        }
        self.heal_requests(project, &run.id).await
    }

    /// Starts healing one cause of a run's failures, and returns once its start is logged. What it
    /// asks for is checked first, so a session that can't start fails here and leaves none:
    /// - `INVALID_ARGS` for a run or a cause `heal_requests` doesn't give, a flow that has changed
    ///   since the run, an unknown environment or a `${vars.…}` without a value;
    /// - `CONFIG_INVALID` when `crampet.yaml` pins no device or an invalid one;
    /// - `FLOW_INVALID` when the project's flows don't read;
    /// - `UNSUPPORTED` for a platform Crampet can't run here;
    /// - `AGENT_BACKEND_UNAVAILABLE` when `claude` can't be found and the cause needs an agent;
    /// - `STORAGE_FAILED` when the run's folder, the session's log or the index can't be used.
    ///
    /// Needs a Tokio runtime: the session runs as a task of its own, after the heal sessions
    /// already at work.
    #[expect(clippy::too_many_lines, reason = "one step after another, in order")]
    pub async fn start_heal(
        &self,
        project: &Project,
        request: HealRequest,
    ) -> Result<HealHandle, CrampetError> {
        let project = &Self::reload(project)?;
        let Some(platform) = project.config.targets.platforms().first().copied() else {
            return Err(no_target());
        };
        let app_id = project.config.targets.target(platform)?.app_id().to_owned();
        self.adapters().on(platform)?;
        let device = device_spec(
            request.device.as_ref(),
            request.locale.as_ref(),
            &project.config.device,
        )?;
        let (run, run_folder) = self.finished_run(project, &request.run).await?;
        let record = RunRecord::read(&run_folder, &app_id)?;
        if !causes(&record.results).contains(&request.cause) {
            return Err(CrampetError::new(
                Code::InvalidArguments,
                format!(
                    "Run {} has no such failure at step `{}` of `{}`",
                    run.id, request.cause.step, request.cause.flow_id
                ),
            ));
        }
        let Some(failed) = record
            .results
            .iter()
            .find(|result| result.flow_id == request.cause.failed_flow)
        else {
            return Err(CrampetError::new(Code::Internal, "The cause has no result"));
        };
        let library = self.library(project).await?;
        let flow = unchanged_flow(&library, &record, &request.cause)?;

        let id = SessionId::new();
        let SessionValues {
            secrets,
            provider,
            redaction,
            variables,
        } = self.session_values(
            project,
            request.environment.as_deref(),
            &request.variables,
            id.to_string(),
            platform,
        )?;
        variables.check(std::slice::from_ref(&flow), &library)?;

        let origin = Origin {
            id,
            project_id: project.id().clone(),
            run_id: run.id,
            app_id: app_id.clone(),
        };
        let (session, started) = HealSession::start(origin, request.cause.clone(), failed)?;
        let folder = SessionStore::new(&self.configuration().store).folder(&id, project.id());
        // Asked for only now: a cause the rules decide needs no agent and no sign-in.
        let backend = if session.state().is_terminal() {
            None
        } else {
            Some(self.agent_backend().await?)
        };
        let repository: Arc<dyn HealRepository> = Arc::new(self.heal_repository()?);
        let heal = HealRecord {
            id,
            project_id: project.id().clone(),
            run_id: run.id,
            flow_id: request.cause.failed_flow.clone(),
            started_at: SystemTime::now(),
            state: session.state(),
            class: session.class(),
            cost_usd: 0.0,
            decision: None,
        };
        // The log first: a heal recorded without one would never end.
        let log = Arc::new(LiveSession::new(id, folder, redaction.clone())?);
        repository.insert(&heal).await?;
        let keeper = (request.keeps_driver == KeepsDriver::InProcess)
            .then(|| self.kept_drivers().keeper(&project.root));
        let pipeline = HealPipeline {
            engine: self.clone(),
            project: project.clone(),
            platform,
            app_id,
            device,
            keeps_driver: request.keeps_driver,
            keeper,
            library,
            flow,
            variables,
            secrets: Secrets {
                values: secrets,
                provider: Arc::new(provider),
                redaction,
            },
            run_session: run.session_id,
            run_build: run.setup.build.clone(),
            healing: Arc::clone(&self.adapters().healing),
            backend,
            repository,
            record: heal,
            log,
        };
        pipeline.started(&session, &started)?;
        self.started().start(Arc::clone(&pipeline.log));
        tracing::info!(
            session = %id,
            run = %run.id,
            project = %project.id(),
            flow = %pipeline.flow.id,
            "heal started"
        );
        let handle = HealHandle {
            session: id,
            folder: SessionFiles::from(&pipeline.log.folder),
        };
        // The session outlives `start_heal`: the caller follows it with `events` and stops it
        // with `cancel`.
        tokio::spawn(pipeline.execute(session));
        Ok(handle)
    }

    /// The run `id` of `project`, over, and its session's folder.
    async fn finished_run(
        &self,
        project: &Project,
        id: &RunId,
    ) -> Result<(Run, SessionFolder), CrampetError> {
        let run = SqliteRunRepository::new(self.index()?)
            .run(id)
            .await?
            .filter(|run| run.project_id == *project.id())
            .ok_or_else(|| {
                CrampetError::new(
                    Code::InvalidArguments,
                    format!("The project has no run {id}"),
                )
            })?;
        // This engine's own run may have its folder outside the store (`--artifacts-dir`).
        let folder = self.folder_of(&run.session_id).await?;
        if !folder.events().exists() {
            return Err(CrampetError::new(
                Code::StorageFailed,
                format!("Run {id} has no log in the store"),
            )
            .with_hint(
                "A run with --artifacts-dir keeps its log there: only that command can heal it",
            ));
        }
        // A run whose process died stays `running` in the index, and is over (ADR-0016).
        if run.status == RunStatus::Running && Self::is_writing(folder.path()) {
            return Err(CrampetError::new(
                Code::InvalidArguments,
                format!("Run {id} is still running"),
            ));
        }
        Ok((run, folder))
    }
}

/// The flow that failed, when it and every flow it calls read as they did in the run: a repair
/// of another version would be of another failure. `INVALID_ARGS` otherwise.
fn unchanged_flow(
    library: &FlowLibrary,
    record: &RunRecord,
    cause: &Cause,
) -> Result<crampet_flows::Flow, CrampetError> {
    let changed = |flow: &dyn std::fmt::Display| {
        CrampetError::new(
            Code::InvalidArguments,
            format!("The flow `{flow}` has changed since the run"),
        )
        .with_hint("Run the flow again, then heal that run")
    };
    let flow = library
        .flow(&cause.failed_flow)
        .map_err(|_| changed(&cause.failed_flow))?;
    for reached in library.reachable(std::slice::from_ref(flow)) {
        if record.texts.get(&reached.id) != Some(&reached.yaml()) {
            return Err(changed(&reached.id));
        }
    }
    Ok(flow.clone())
}

#[track_caller]
fn no_target() -> CrampetError {
    CrampetError::new(Code::ConfigInvalid, "crampet.yaml has no target to run")
}
