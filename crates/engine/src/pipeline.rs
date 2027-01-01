use std::collections::HashMap;
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Instant;

use crampet_device::{DeviceLifecycle, DeviceSession, DeviceSpec, LaunchedDriver};
use crampet_execution::{
    AppUnderTest, Run, RunEvent, RunRepository, RunResult, RunResultStatus, RunSetup, RunStatus,
    Runner, Variables,
};
use crampet_flows::{Flow, FlowLibrary};
use crampet_primitives::error::Code;
use crampet_primitives::{CrampetError, FlowId, Platform, RunId, SecretRedaction};
use crampet_projects::Project;

use crate::contexts::runner_configuration;
use crate::device_preparation::{Preparation, PreparedDevice};
use crate::kept_drivers::{Keeper, ReusableDriver};
use crate::live_session::LiveSession;
use crate::request::RunRequest;
use crate::session_event::{
    FlowRecord, FlowText, LogLevel, SessionEntry, SessionEvent, SessionState, StepRecord,
};
use crate::{Engine, elapsed_ms};

/// How many times a run starts its driver again, at most once for a flow (D86).
const MAX_RESTARTS: usize = 3;

/// A run session's work, once `start_run` has checked its inputs (docs/03-domain-model.md, Run
/// session): `building` the app and the driver, `preparingDevice` (boot in the run's locale,
/// install, start the driver), then `runStarted` and `executing` each flow with `Runner`, and a
/// terminal state. No LLM anywhere (boundary 4).
///
/// The log comes first: each event is recorded, then the index is written from it, with the
/// entry's time (D37). The run is in the index only from `runStarted`, once the device is ready.
pub(crate) struct RunPipeline {
    pub(crate) run: RunId,
    pub(crate) project: Project,
    pub(crate) request: RunRequest,
    /// Set when the request keeps its driver.
    pub(crate) keeper: Option<Keeper>,
    pub(crate) library: FlowLibrary,
    pub(crate) flows: Vec<Flow>,
    /// The canonical text of every flow the run can reach (D46), by id.
    pub(crate) texts: HashMap<FlowId, String>,
    pub(crate) device: DeviceSpec,
    pub(crate) app_id: String,
    pub(crate) variables: Variables,
    /// The run's secrets, which the driver's log hides as the session's events do (D43).
    pub(crate) redaction: SecretRedaction,
    pub(crate) platform: Platform,
    pub(crate) engine: Engine,
    pub(crate) runs: Arc<dyn RunRepository>,
    pub(crate) session: Arc<LiveSession>,
}

/// What cleanup needs of a run that was cancelled midway: its future is dropped with them.
#[derive(Default)]
struct Progress {
    driver: Option<Arc<dyn LaunchedDriver>>,
    /// The same driver once the device is ready, for a run that keeps it.
    reusable: Option<ReusableDriver>,
    is_recorded: bool,
}

impl RunPipeline {
    /// Runs the session to its end, whatever happens; `LiveSession::request_cancel` ends it
    /// `cancelled`.
    pub(crate) async fn execute(self) {
        let started = Instant::now();
        let progress = Mutex::new(Progress::default());
        let mut cancelled = self.session.cancelled();
        // Dropping the run's future on a cancel stops whatever it awaits; cleanup comes after.
        let ended = tokio::select! {
            biased;
            _ = cancelled.wait_for(|cancelled| *cancelled) => Err(None),
            result = self.prepare_and_run(&progress) => result.map_err(Some),
        };
        let (state, failure) = match ended {
            Ok(()) => (SessionState::Completed, None),
            Err(None) => (SessionState::Cancelled, None),
            Err(Some(error)) => (SessionState::Error, Some(error)),
        };
        let Progress {
            driver,
            reusable,
            is_recorded: recorded,
        } = progress
            .into_inner()
            .unwrap_or_else(PoisonError::into_inner);
        // The driver gets its shutdown request and grace period, and the end is still logged
        // and indexed.
        self.session.device_stopped();
        self.session.stop_recording().await;
        // After a cancel or an error the driver may still be in the middle of something.
        let reusable = reusable.filter(|_| state == SessionState::Completed);
        if let Some(lease) = reusable.as_ref().and_then(|driver| driver.lease.as_ref()) {
            lease.release(true).await;
        } else if let (Some(driver), Some(keeper)) = (reusable, &self.keeper) {
            self.engine.kept_drivers().keep(driver, keeper).await;
        } else {
            if let Some(driver) = driver {
                driver.stop().await;
            }
            // One a cancelled preparation had taken or started.
            self.engine.kept_drivers().stopped().await;
        }
        let code = failure.as_ref().map(|error| error.code);
        self.finish(state, failure, recorded).await;
        tracing::info!(
            session = %self.session.id,
            run = %self.run,
            state = ?state,
            code = ?code,
            elapsed_ms = elapsed_ms(started),
            "run ended"
        );
    }

    #[expect(clippy::too_many_lines, reason = "one step after another, in order")]
    async fn prepare_and_run(&self, progress: &Mutex<Progress>) -> Result<(), CrampetError> {
        let lifecycle = Arc::clone(&self.engine.adapters().on(self.platform)?.devices);
        let log = self.session.folder.artifacts().join("driver.log");
        let clears_state = self
            .flows
            .first()
            .is_some_and(|flow| flow.preconditions.clears_state());
        let prepared = self
            .engine
            .prepare_device(
                Preparation {
                    project: &self.project,
                    platform: self.platform,
                    spec: &self.device,
                    driver_log: &log,
                    redaction: &self.redaction,
                    keeper: self.keeper.as_ref(),
                    background: self.engine.background_for(self.request.keeps_driver),
                    clears_state_of: clears_state.then_some(self.app_id.as_str()),
                },
                || {
                    self.record(&SessionEvent::state_changed(SessionState::Building))
                        .map(drop)
                },
                || {
                    self.record(&SessionEvent::state_changed(SessionState::PreparingDevice))
                        .map(drop)
                },
                |driver| {
                    progress
                        .lock()
                        .unwrap_or_else(PoisonError::into_inner)
                        .driver = Some(Arc::clone(driver));
                },
            )
            .await;
        let prepared = {
            let mut progress = progress.lock().unwrap_or_else(PoisonError::into_inner);
            match prepared {
                Ok(prepared) => {
                    progress.reusable = Some(prepared.driver.clone());
                    prepared
                }
                Err(error) => {
                    // Stopped or kept already.
                    progress.driver = None;
                    return Err(error);
                }
            }
        };
        let PreparedDevice {
            info,
            services_off,
            build,
            driver:
                ReusableDriver {
                    running: mut driver,
                    ..
                },
        } = prepared;
        self.session.device_up(driver.ui());
        if let Some(pace) = self.request.recording.pace() {
            self.session.start_recording(pace)?;
        }
        self.record(&SessionEvent::ArtifactCreated {
            path: "driver.log".to_owned(),
        })?;

        let setup = RunSetup {
            platform: self.platform,
            device_name: info.name.clone(),
            os_name: info.os_name.clone(),
            os_version: info.os_version.clone(),
            locale: self.device.locale.clone(),
            services_off,
            build: Some(build.fingerprint.clone()),
            revision: None,
            trigger: self.request.trigger,
            environment: self.request.environment.clone(),
            heal_mode: self.request.heal_mode(self.project.config.healing.mode),
        };
        let mut texts: Vec<FlowText> = self
            .texts
            .iter()
            .map(|(id, text)| FlowText {
                id: id.clone(),
                text: text.clone(),
            })
            .collect();
        texts.sort_by(|a, b| a.id.cmp(&b.id));
        let started = self.record(&SessionEvent::RunStarted {
            run_id: self.run,
            project_id: self.project.id().clone(),
            setup: setup.clone(),
            flows: texts,
        })?;
        self.runs
            .insert(&Run {
                id: self.run,
                project_id: self.project.id().clone(),
                session_id: self.session.id,
                setup,
                started_at: started.at,
                status: RunStatus::Running,
                finished_at: None,
            })
            .await?;
        progress
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .is_recorded = true;

        self.record(&SessionEvent::state_changed(SessionState::Executing))?;
        let library = Arc::new(self.library.clone());
        // The flows during which the driver was started again.
        let mut restarted = Vec::new();
        let retries = self
            .request
            .retries
            .unwrap_or(self.project.config.defaults.retries);
        for (index, flow) in self.flows.iter().enumerate() {
            let mut runner = Runner::new(
                AppUnderTest {
                    app_id: self.app_id.clone(),
                    build: build.artifact.clone(),
                    is_newly_installed: clears_state && index == 0,
                },
                info.id.clone(),
                Arc::clone(&lifecycle),
                library.clone(),
                runner_configuration(&self.project.config),
            );
            for attempt in 1.. {
                if attempt > 1 {
                    // A retry starts from a clean state.
                    reinstall(lifecycle.as_ref(), &mut runner).await?;
                }
                let result = self
                    .run_flow(flow, attempt, &runner, driver.as_ref())
                    .await?;
                // A flow that couldn't go on says nothing that running it again would settle.
                let runs_again = result.status == RunResultStatus::Failed && attempt <= retries;
                if has_stopped(driver.as_ref(), &result).await {
                    let is_last = !runs_again && index + 1 == self.flows.len();
                    let next = self
                        .after_driver_stopped(flow, is_last, &mut restarted, progress)
                        .await?;
                    if let Some(next) = next {
                        driver = next;
                    }
                }
                if !runs_again {
                    break;
                }
            }
        }
        Ok(())
    }

    /// Lets go of the driver that stopped during `flow`, and starts another for the flows left
    /// (D86); `None` after the last. `DRIVER_UNAVAILABLE` once it has stopped too often.
    async fn after_driver_stopped(
        &self,
        flow: &Flow,
        is_last: bool,
        restarted: &mut Vec<FlowId>,
        progress: &Mutex<Progress>,
    ) -> Result<Option<Arc<dyn LaunchedDriver>>, CrampetError> {
        self.session.device_restarting();
        // Out of `progress`, so the run's end can't keep it for another.
        let stopped = {
            let mut progress = progress.lock().unwrap_or_else(PoisonError::into_inner);
            progress.driver = None;
            progress.reusable.take()
        }
        .expect("a run has its driver while it runs flows");
        let is_over_limit = restarted.len() == MAX_RESTARTS || restarted.contains(&flow.id);
        let starts_again = !is_last && !is_over_limit;
        let kept = self.engine.kept_drivers();
        // The guard stops it even if the run is cancelled now.
        let stopped = kept.guard(stopped);
        self.record(&SessionEvent::Log {
            level: LogLevel::Warning,
            message: format!(
                "The driver stopped during `{}`{}",
                flow.id,
                if starts_again {
                    "; starting it again"
                } else {
                    ""
                }
            ),
        })?;
        if !starts_again {
            stopped.stop().await;
            if is_over_limit {
                return Err(CrampetError::new(
                    Code::DriverUnavailable,
                    format!(
                        "The driver stopped during `{}`: it starts again at most once for a flow \
                         and {MAX_RESTARTS} times in a run",
                        flow.id
                    ),
                )
                .with_hint(format!(
                    "Its logs are in {}",
                    self.session.folder.artifacts().display()
                )));
            }
            return Ok(None);
        }
        restarted.push(flow.id.clone());
        // A log of its own: the one that stopped keeps what it said.
        let name = format!("driver-{}.log", restarted.len() + 1);
        let log = self.session.folder.artifacts().join(&name);
        let drivers = Arc::clone(&self.engine.adapters().on(self.platform)?.drivers);
        let new = kept
            .replace(stopped, drivers.as_ref(), &log, &self.redaction)
            .await?;
        let running = Arc::clone(&new.running);
        {
            let mut progress = progress.lock().unwrap_or_else(PoisonError::into_inner);
            progress.driver = Some(Arc::clone(&running));
            progress.reusable = Some(new);
        }
        self.session.device_up(running.ui());
        self.record(&SessionEvent::ArtifactCreated { path: name })?;
        Ok(Some(running))
    }

    /// Runs one flow on a fresh device session, then writes its evidence (D30) and its result.
    async fn run_flow(
        &self,
        flow: &Flow,
        attempt: u32,
        runner: &Runner,
        driver: &dyn LaunchedDriver,
    ) -> Result<RunResult, CrampetError> {
        self.record(&SessionEvent::RunFlowStarted {
            flow_id: flow.id.clone(),
        })?;
        tracing::info!(session = %self.session.id, flow = %flow.id, "flow started");
        let device_session = DeviceSession::with_timing(
            self.app_id.clone(),
            driver.ui(),
            self.engine.adapters().timing,
        );
        // The runner reports synchronously, in order; the first event the log can't take stops
        // the flow's events, and fails the run once the flow returns.
        let failure: Mutex<Option<CrampetError>> = Mutex::new(None);
        let events = |event: RunEvent| {
            let mut failure = failure.lock().unwrap_or_else(PoisonError::into_inner);
            if failure.is_some() {
                return;
            }
            if let Err(error) = self.record(&SessionEvent::from(event)) {
                *failure = Some(error);
            }
        };
        let mut result = runner
            .run(flow, &device_session, &self.variables, &events)
            .await;
        if let Some(error) = failure.into_inner().unwrap_or_else(PoisonError::into_inner) {
            return Err(error);
        }
        if attempt > 1 && result.status == RunResultStatus::Passed {
            result.status = RunResultStatus::Flaky;
        }
        tracing::info!(
            session = %self.session.id,
            flow = %flow.id,
            attempt,
            status = ?result.status,
            steps = result.steps.len(),
            elapsed_ms = u64::try_from(result.duration.as_millis()).unwrap_or(u64::MAX),
            "flow finished"
        );
        self.session.record_evidence(&result, attempt)?;
        let finished = self.record(&SessionEvent::RunFlowFinished {
            result: FlowRecord::from(&result),
        })?;
        self.runs
            .append(&result, &self.texts, finished.at, &self.run)
            .await?;
        Ok(result)
    }

    /// Logs the terminal state and, when the run is in the index, its end at the same time; then
    /// ends the session's streams, with the error when either couldn't be written.
    async fn finish(&self, state: SessionState, error: Option<CrampetError>, recorded: bool) {
        let failure = async {
            let entry = self.record(&SessionEvent::StateChanged { state, error })?;
            if recorded {
                self.runs
                    .finish(&self.run, run_status(state), entry.at)
                    .await?;
            }
            Ok::<(), CrampetError>(())
        }
        .await
        .err();
        // Before the streams end, so a caller that has seen its stream end finds the session
        // dropped; `events` replays the log in between, which has its last entry.
        self.engine.drop_session(&self.session, failure.is_none());
        self.session.end(failure.as_ref());
    }

    fn record(&self, event: &SessionEvent) -> Result<SessionEntry, CrampetError> {
        self.session.record(event)
    }
}

/// Puts the app back with none of its data, so the runner doesn't have to.
async fn reinstall(
    lifecycle: &dyn DeviceLifecycle,
    runner: &mut Runner,
) -> Result<(), CrampetError> {
    lifecycle
        .reinstall(&runner.app.app_id, &runner.app.build, &runner.device)
        .await?;
    runner.app.is_newly_installed = true;
    Ok(())
}

/// Whether the driver stopped serving during the flow: it exited, or the flow couldn't reach it
/// and it doesn't answer (its test runner can die before `xcodebuild` does).
async fn has_stopped(driver: &dyn LaunchedDriver, result: &RunResult) -> bool {
    driver.has_exited().await
        || (result
            .divergence
            .as_ref()
            .is_some_and(|divergence| divergence.error.code == Code::DriverUnavailable)
            && !driver.answers().await)
}

impl From<RunEvent> for SessionEvent {
    fn from(event: RunEvent) -> Self {
        match event {
            RunEvent::StepStarted {
                path,
                flow_id,
                intent,
            } => SessionEvent::RunStepStarted {
                path,
                flow_id,
                intent,
            },
            RunEvent::StepFinished(step) => SessionEvent::RunStepResult {
                step: StepRecord::from(step.as_ref()),
            },
        }
    }
}

/// The status of a run whose session ended in `state`, a terminal one.
fn run_status(state: SessionState) -> RunStatus {
    match state {
        SessionState::Completed => RunStatus::Completed,
        SessionState::Cancelled => RunStatus::Cancelled,
        SessionState::Error
        | SessionState::Abandoned
        | SessionState::Queued
        | SessionState::Building
        | SessionState::PreparingDevice
        | SessionState::Executing => RunStatus::Error,
    }
}

impl Engine {
    /// Lets go of a session that ended. Once its terminal entry is in its log (`ended`) only its
    /// folder is kept: an engine kept open across many runs (the app) holds neither the sessions
    /// nor their secrets. A log without one stays with its session, whose replay just ends; read
    /// from the folder, it would look abandoned.
    pub(crate) fn drop_session(&self, session: &LiveSession, ended: bool) {
        if ended {
            self.started().end(session);
        }
    }
}
