//! The heal session's device: preparing it, running the failed flow on it, and letting it go.

use std::collections::HashMap;
use std::sync::{Arc, PoisonError};

use crampet_agent_tools::{LifecycleRelauncher, ToolBudget};
use crampet_device::{DeviceId, DeviceLifecycle, DeviceSession, LaunchedDriver};
use crampet_execution::{AppUnderTest, RunResult, Runner, Screenshots};
use crampet_flows::{Flow, FlowLibrary};
use crampet_healing::session::{Input, State};
use crampet_primitives::CrampetError;
use crampet_primitives::error::Code;
use crampet_projects::Build;
use crampet_projects::config::{AgentRole, Budget};

use super::ports::HealLog;
use super::{HealPipeline, Work, lost};
use crate::contexts::runner_configuration;
use crate::device_preparation::{Preparation, PreparedDevice};
use crate::kept_drivers::ReusableDriver;
use crate::session_event::{FlowRecord, SessionEvent};

/// A prepared device and the one session on it, which the runs and the Healer share.
pub(super) struct Device {
    pub(super) driver: Arc<dyn LaunchedDriver>,
    pub(super) session: Arc<DeviceSession>,
    pub(super) relauncher: Arc<LifecycleRelauncher>,
    id: DeviceId,
    lifecycle: Arc<dyn DeviceLifecycle>,
    build: Build,
    /// Whether the app was installed with no data and hasn't run since.
    is_newly_installed: bool,
}

impl HealPipeline {
    /// The session has its turn: its budget and its time start now.
    pub(super) fn begin(&self, work: &mut Work) {
        let budget = self
            .project
            .config
            .agents()
            .get(AgentRole::Healer)
            .budget
            .unwrap_or(Budget::HEAL);
        work.deadline = tokio::time::Instant::now() + budget.max_time;
        work.log = Some(Arc::new(HealLog::new(
            Arc::clone(&self.log),
            Arc::new(ToolBudget::new(budget)),
        )));
    }

    /// Prepares the device and runs the failed flow once, from clean state.
    pub(super) async fn reproduce(&self, work: &mut Work) -> Result<Input, CrampetError> {
        match self.prepare(work).await {
            Ok(device) => work.device = Some(device),
            Err(error) => return Ok(self.environment_failed(&error)),
        }
        self.log.record(&SessionEvent::ArtifactCreated {
            path: "driver.log".to_owned(),
        })?;
        let screenshots = runner_configuration(&self.project.config).screenshots;
        let result = match self
            .run_flow(work, &self.flow, &self.library, screenshots)
            .await?
        {
            Ok(result) => result,
            Err(input) => return Ok(input),
        };
        let device = work.device.as_ref().ok_or_else(|| lost("device"))?;
        let same_build = self
            .run_build
            .as_ref()
            .is_none_or(|build| *build == device.build.fingerprint);
        Ok(Input::Reproduced {
            result: Box::new(result),
            same_build,
        })
    }

    /// Runs the flow with the repairs as often as the project asks, up to the first run that
    /// doesn't pass.
    pub(super) async fn verify(&self, work: &mut Work) -> Result<Input, CrampetError> {
        let library = self.repaired(work.session.repairs())?;
        let flow = library.flow(&self.flow.id)?.clone();
        let runs =
            u32::try_from(self.project.config.defaults.verification_runs).unwrap_or(u32::MAX);
        for _ in 0..runs {
            // Before and after pictures of every step.
            let result = match self
                .run_flow(work, &flow, &library, Screenshots::EveryStep)
                .await?
            {
                Ok(result) => result,
                Err(input) => return Ok(input),
            };
            if result.divergence.is_some() {
                return Ok(Input::VerificationFailed(Box::new(result)));
            }
        }
        Ok(Input::Verified { runs })
    }

    async fn prepare(&self, work: &mut Work) -> Result<Device, CrampetError> {
        let lifecycle = Arc::clone(&self.engine.adapters().on(self.platform)?.devices);
        let driver_log = self.log.folder.artifacts().join("driver.log");
        let clears_state = self.flow.preconditions.clears_state();
        // The Healer restarts the app as the flow launches it.
        let (arguments, environment) = match &self.flow.preconditions.launch_app {
            Some(launch) => self.variables.launch_values(launch).await?,
            None => (Vec::new(), HashMap::new()),
        };
        let prepared = self
            .engine
            .prepare_device(
                Preparation {
                    project: &self.project,
                    platform: self.platform,
                    spec: &self.device,
                    driver_log: &driver_log,
                    redaction: &self.secrets.redaction,
                    keeper: self.keeper.as_ref(),
                    background: self.engine.background_for(self.keeps_driver),
                    clears_state_of: clears_state.then_some(self.app_id.as_str()),
                },
                || Ok(()),
                || Ok(()),
                |driver| *work.driver() = Some(Arc::clone(driver)),
            )
            .await;
        let prepared = match prepared {
            Ok(prepared) => prepared,
            Err(error) => {
                // Stopped or kept already.
                work.driver().take();
                return Err(error);
            }
        };
        let PreparedDevice {
            info,
            build,
            driver,
            ..
        } = prepared;
        work.reusable = Some(driver.clone());
        let ReusableDriver {
            running: driver, ..
        } = driver;
        self.log.device_up(driver.ui());
        let relauncher = Arc::new(LifecycleRelauncher::new(
            Arc::clone(&lifecycle),
            info.id.clone(),
            self.app_id.clone(),
            build.artifact.clone(),
            arguments,
            environment,
        ));
        Ok(Device {
            session: Arc::new(DeviceSession::with_timing(
                self.app_id.clone(),
                driver.ui(),
                self.engine.adapters().timing,
            )),
            relauncher,
            id: info.id,
            lifecycle,
            build,
            is_newly_installed: clears_state,
            driver,
        })
    }

    /// One run of `flow`, logged with its evidence. `Err` is the input of a device that failed
    /// under it.
    async fn run_flow(
        &self,
        work: &mut Work,
        flow: &Flow,
        library: &FlowLibrary,
        screenshots: Screenshots,
    ) -> Result<Result<RunResult, Input>, CrampetError> {
        let device = work.device.as_mut().ok_or_else(|| lost("device"))?;
        let mut configuration = runner_configuration(&self.project.config);
        configuration.screenshots = screenshots;
        let runner = Runner::new(
            AppUnderTest {
                app_id: self.app_id.clone(),
                build: device.build.artifact.clone(),
                is_newly_installed: std::mem::take(&mut device.is_newly_installed),
            },
            device.id.clone(),
            Arc::clone(&device.lifecycle),
            Arc::new(library.clone()),
            configuration,
        );
        let mut result = runner
            .run(flow, &device.session, &self.variables, &|_| {})
            .await;
        self.redact(&mut result);
        work.runs += 1;
        self.log.record_evidence(&result, work.runs)?;
        self.log.record(&SessionEvent::HealFlowRun {
            attempt: work.runs,
            result: FlowRecord::from(&result),
        })?;
        Ok(match self.driver_failure(work).await {
            Some(input) => Err(input),
            None => Ok(result),
        })
    }

    /// The runner hides the secrets a run typed; one a screen shows without that is hidden too.
    fn redact(&self, result: &mut RunResult) {
        let screens = result.steps.iter_mut().map(|step| &mut step.snapshot);
        let divergence = result.divergence.as_mut();
        let stopped = divergence.map(|divergence| {
            divergence.error = divergence.error.redacting(&self.secrets.redaction);
            &mut divergence.snapshot
        });
        for screen in screens.chain(stopped).flatten() {
            *screen = screen.redacting_secrets(&self.secrets.values);
        }
    }

    /// The input of a driver that stopped under the session: nothing it showed counts.
    pub(super) async fn driver_failure(&self, work: &Work) -> Option<Input> {
        let device = work.device.as_ref()?;
        // Its test runner can die before `xcodebuild` does, so exiting isn't the only sign.
        if device.driver.answers().await {
            return None;
        }
        Some(self.environment_failed(&CrampetError::new(
            Code::DriverUnavailable,
            "The driver stopped during the heal session",
        )))
    }

    pub(super) fn environment_failed(&self, error: &CrampetError) -> Input {
        Input::EnvironmentFailed(error.redacting(&self.secrets.redaction))
    }

    /// Keeps the driver of a session that got to a result, and stops any other, as a run does.
    pub(super) async fn stop_device(&self, work: &mut Work) {
        let driver = work
            .driver
            .get_mut()
            .unwrap_or_else(PoisonError::into_inner)
            .take();
        // After a cancel or a failure the driver may still be in the middle of something.
        let reusable = work.reusable.take().filter(|_| {
            !matches!(
                work.session.state(),
                State::Cancelled | State::Failed | State::EnvironmentIssue
            )
        });
        work.device = None;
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
    }
}
