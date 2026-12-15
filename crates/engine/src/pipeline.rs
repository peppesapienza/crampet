use std::collections::HashMap;
use std::path::Path;
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Instant;

use crampet_device::{DeviceInfo, DeviceSession, DeviceSpec, LaunchedDriver};
use crampet_execution::{
    AppUnderTest, Run, RunEvent, RunRepository, RunSetup, RunStatus, Runner, Variables,
};
use crampet_flows::{Flow, FlowLibrary};
use crampet_primitives::error::Code;
use crampet_primitives::{CrampetError, FlowId, Platform, RunId, SecretRedaction};
use crampet_projects::{Build, Project};

use crate::contexts::runner_configuration;
use crate::live_session::LiveSession;
use crate::request::RunRequest;
use crate::session_event::{
    FlowRecord, FlowText, SessionEntry, SessionEvent, SessionState, StepRecord,
};
use crate::{Engine, elapsed_ms};

/// A device ready to be driven: booted, the app installed, the driver up.
pub(crate) struct PreparedDevice {
    pub(crate) info: DeviceInfo,
    pub(crate) build: Build,
    pub(crate) driver: Box<dyn LaunchedDriver>,
}

impl Engine {
    /// What a run and a device session both start from: boots `spec`, builds the app and the
    /// driver, installs the app and starts the driver, writing its log to `driver_log` with
    /// `redaction`'s secrets hidden (D43). `building` is called before the build starts,
    /// `preparing_device` once the builds are done, before the device is touched. On failure
    /// nothing is left running.
    #[expect(clippy::too_many_arguments, reason = "two phase callbacks")]
    pub(crate) async fn prepare_device(
        &self,
        project: &Project,
        platform: Platform,
        spec: &DeviceSpec,
        driver_log: &Path,
        redaction: &SecretRedaction,
        building: impl FnOnce() -> Result<(), CrampetError>,
        preparing_device: impl FnOnce() -> Result<(), CrampetError>,
    ) -> Result<PreparedDevice, CrampetError> {
        let adapters = self.adapters().on(platform)?.clone();
        let started = Instant::now();
        building()?;
        // Booting needs neither build, and a cold boot takes as long as a build. A failed build
        // is reported before the boot is: the boot's outcome is looked at only once both builds
        // are done, as `async let` does in the Swift build.
        // The device adapter logs the boot, the install and the driver's start, with more than
        // the engine knows; the engine logs the whole phase.
        let boot = adapters.devices.boot(spec);
        tokio::pin!(boot);
        let builds = async {
            tokio::join!(
                self.build(project, platform, false),
                adapters.drivers.build()
            )
        };
        tokio::pin!(builds);
        let mut booted = None;
        let (build, driver_build) = loop {
            tokio::select! {
                result = &mut boot, if booted.is_none() => booted = Some(result),
                built = &mut builds => break built,
            }
        };
        let build = build?;
        let driver_build = driver_build?;

        preparing_device()?;
        let info = match booted {
            Some(result) => result?,
            None => boot.await?,
        };
        adapters.devices.install(&build.artifact, &info.id).await?;
        let driver = adapters
            .drivers
            .start(&driver_build, &info.id, driver_log, redaction)
            .await?;
        tracing::info!(
            device = %info.name,
            os = %info.os_version,
            elapsed_ms = elapsed_ms(started),
            "device prepared"
        );
        Ok(PreparedDevice {
            info,
            build,
            driver,
        })
    }
}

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
        let (driver, recorded) = {
            let progress = progress.lock().unwrap_or_else(PoisonError::into_inner);
            (progress.driver.clone(), progress.is_recorded)
        };
        // The driver gets its shutdown request and grace period, and the end is still logged
        // and indexed.
        self.session.device_stopped();
        self.session.stop_recording().await;
        if let Some(driver) = driver {
            driver.stop().await;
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
        let prepared = self
            .engine
            .prepare_device(
                &self.project,
                self.platform,
                &self.device,
                &log,
                &self.redaction,
                || {
                    self.record(&SessionEvent::state_changed(SessionState::Building))
                        .map(drop)
                },
                || {
                    self.record(&SessionEvent::state_changed(SessionState::PreparingDevice))
                        .map(drop)
                },
            )
            .await?;
        let PreparedDevice {
            info,
            build,
            driver,
        } = prepared;
        let driver: Arc<dyn LaunchedDriver> = Arc::from(driver);
        progress
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .driver = Some(Arc::clone(&driver));
        self.session.device_up(driver.ui());
        if self.request.record_screen {
            self.session.start_recording(driver.ui())?;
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
            build: Some(build.fingerprint.clone()),
            revision: None,
            trigger: self.request.trigger,
            environment: self.request.environment.clone(),
            heal_mode: self.request.heal,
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
        let runner = Runner::new(
            AppUnderTest {
                app_id: self.app_id.clone(),
                build: build.artifact.clone(),
            },
            info.id.clone(),
            lifecycle,
            Arc::new(self.library.clone()),
            runner_configuration(&self.project.config),
        );
        for flow in &self.flows {
            self.run_flow(flow, &runner, driver.as_ref()).await?;
            if driver.has_exited().await {
                return Err(CrampetError::new(
                    Code::DriverUnavailable,
                    format!("The driver exited during `{}`", flow.id),
                )
                .with_hint(format!("Its log is {}", log.display())));
            }
        }
        Ok(())
    }

    /// Runs one flow on a fresh device session, then writes its evidence (D30) and its result.
    async fn run_flow(
        &self,
        flow: &Flow,
        runner: &Runner,
        driver: &dyn LaunchedDriver,
    ) -> Result<(), CrampetError> {
        self.record(&SessionEvent::RunFlowStarted {
            flow_id: flow.id.clone(),
        })?;
        tracing::info!(session = %self.session.id, flow = %flow.id, "flow started");
        let device_session = DeviceSession::new(self.app_id.clone(), driver.ui());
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
        let result = runner
            .run(flow, &device_session, &self.variables, &events)
            .await;
        if let Some(error) = failure.into_inner().unwrap_or_else(PoisonError::into_inner) {
            return Err(error);
        }
        tracing::info!(
            session = %self.session.id,
            flow = %flow.id,
            status = ?result.status,
            steps = result.steps.len(),
            elapsed_ms = u64::try_from(result.duration.as_millis()).unwrap_or(u64::MAX),
            "flow finished"
        );
        self.session.record_evidence(&result)?;
        let finished = self.record(&SessionEvent::RunFlowFinished {
            result: FlowRecord::from(&result),
        })?;
        self.runs
            .append(&result, &self.texts, finished.at, &self.run)
            .await?;
        Ok(())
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
