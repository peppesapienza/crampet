use std::sync::Arc;

use crampet_device::{DeviceId, DeviceInfo};
use crampet_engine::{Recording, RunRequest};
use crampet_execution::Trigger;
use crampet_primitives::{CrampetError, FlowId, SessionId};
use crampet_projects::Project;

use super::RunLauncher;
use crate::step::Step;

/// What a run of the open checkout is set up with, the environment and the device the toolbar
/// picks, and the starting and stopping of runs. `crampet.yaml` pins the model a run uses when no
/// device is picked; heal stays off until healing exists (boundary 4).
#[derive(Debug)]
pub struct RunSetupModel {
    /// The environments `crampet.yaml` declares, sorted.
    pub environments: Vec<String>,
    /// `None` runs without one (D41).
    pub environment: Option<String>,
    /// The simulators a run can pick; empty until read, or when there is none.
    pub devices: Vec<DeviceInfo>,
    /// `None` runs on the model `crampet.yaml` pins.
    pub device: Option<DeviceId>,
    /// The model `crampet.yaml` pins, as the device picker names its default.
    pub pinned_model: Option<String>,
    /// Whether runs record the screen, continuously (`RunRequest::recording`); on by default.
    pub record_screen: bool,
    /// Why the devices couldn't be listed.
    pub devices_failure: Option<CrampetError>,
    pub is_starting: bool,
    /// Why the last run didn't start; the view shows it and clears it.
    pub start_failure: Option<CrampetError>,
    launcher: Arc<dyn RunLauncher>,
    project: Option<Project>,
}

impl RunSetupModel {
    pub fn new(launcher: Arc<dyn RunLauncher>) -> Self {
        Self {
            environments: Vec::new(),
            environment: None,
            devices: Vec::new(),
            device: None,
            pinned_model: None,
            record_screen: true,
            devices_failure: None,
            is_starting: false,
            start_failure: None,
            launcher,
            project: None,
        }
    }

    /// Reads the project's environments and the simulators a run can pick. A device or
    /// environment picked for another project, or one that has gone, is dropped.
    pub async fn open(&mut self, project: Project) {
        self.begin_open(project).run(self).await;
    }

    pub fn begin_open(&mut self, project: Project) -> Step<Self> {
        // A `BTreeMap`'s keys are sorted.
        self.environments = project.config.environments.keys().cloned().collect();
        if self
            .environment
            .as_ref()
            .is_some_and(|e| !self.environments.contains(e))
        {
            self.environment = None;
        }
        // The one a project declares is the one to run in, unless it has several to choose from.
        if self.environment.is_none() && self.environments.len() == 1 {
            self.environment = self.environments.first().cloned();
        }
        self.pinned_model = project.config.device.ios.as_ref().map(|d| d.model.clone());
        self.project = Some(project);
        let launcher = Arc::clone(&self.launcher);
        Step::then(
            async move { launcher.simulators().await },
            Self::finish_open,
        )
    }

    fn finish_open(&mut self, simulators: Result<Vec<DeviceInfo>, CrampetError>) {
        match simulators {
            Ok(devices) => {
                self.devices = devices;
                self.devices_failure = None;
            }
            Err(error) => {
                self.devices = Vec::new();
                self.devices_failure = Some(error);
            }
        }
        if let Some(device) = &self.device
            && !self.devices.iter().any(|d| &d.id == device)
        {
            self.device = None;
        }
    }

    /// The picked device's name, else the pinned model's.
    pub fn device_title(&self) -> &str {
        self.device
            .as_ref()
            .and_then(|id| self.devices.iter().find(|d| &d.id == id))
            .map(|d| d.name.as_str())
            .or(self.pinned_model.as_deref())
            .unwrap_or("Device")
    }

    /// Starts a run of `flows` (every flow when there are none) and the flows with one of
    /// `tags`, in the picked environment on the picked device. Returns the session once queued;
    /// `None` when it didn't start, as `start_failure` says.
    pub async fn start(&mut self, flows: Vec<FlowId>, tags: Vec<String>) -> Option<SessionId> {
        let launch = self.begin_start(flows, tags)?;
        let launched = launch.await;
        self.finish_start(launched)
    }

    /// `start`'s launch, to wait on away from the model; `None` when there's no project or a run
    /// is starting.
    pub fn begin_start(
        &mut self,
        flows: Vec<FlowId>,
        tags: Vec<String>,
    ) -> Option<impl Future<Output = Result<SessionId, CrampetError>> + Send + 'static> {
        let project = self.project.clone()?;
        if self.is_starting {
            return None;
        }
        self.is_starting = true;
        let request = RunRequest {
            flows,
            tags,
            environment: self.environment.clone(),
            device: self.device.clone(),
            trigger: Trigger::App,
            recording: if self.record_screen {
                Recording::Continuous
            } else {
                Recording::Off
            },
            ..RunRequest::default()
        };
        let launcher = Arc::clone(&self.launcher);
        Some(async move { launcher.launch(&project, request).await })
    }

    pub fn finish_start(&mut self, launched: Result<SessionId, CrampetError>) -> Option<SessionId> {
        self.is_starting = false;
        match launched {
            Ok(session) => Some(session),
            Err(error) => {
                self.start_failure = Some(error);
                None
            }
        }
    }

    /// `cancel`, to wait on away from the model.
    pub fn cancelling(&self, session: SessionId) -> impl Future<Output = ()> + Send + 'static {
        let launcher = Arc::clone(&self.launcher);
        async move { launcher.cancel(&session).await }
    }

    pub async fn cancel(&self, session: &SessionId) {
        self.launcher.cancel(session).await;
    }
}
