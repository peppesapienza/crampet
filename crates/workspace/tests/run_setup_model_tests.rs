mod support;

use std::sync::{Arc, Mutex};

use async_trait::async_trait;
use crampet_device::{DeviceId, DeviceInfo, DeviceState, OsVersion};
use crampet_engine::{Recording, RunRequest};
use crampet_execution::{HealMode, Trigger};
use crampet_primitives::error::Code;
use crampet_primitives::{CrampetError, FlowId, SessionId};
use crampet_projects::Project;
use crampet_workspace::runs::{RunLauncher, RunSetupModel};

fn with_environments(names: &[&str]) -> Project {
    support::project(names, Some("iPhone 17"))
}

fn phone() -> DeviceInfo {
    DeviceInfo::new(
        DeviceId::new("phone"),
        "iPhone 17",
        "iOS",
        OsVersion::new(vec![27, 0]),
        DeviceState::Booted,
    )
}

fn air() -> DeviceInfo {
    DeviceInfo::new(
        DeviceId::new("air"),
        "iPhone Air",
        "iOS",
        OsVersion::new(vec![27, 0]),
        DeviceState::Shutdown,
    )
}

#[derive(Debug)]
struct FakeLauncher {
    session: SessionId,
    requests: Mutex<Vec<RunRequest>>,
    cancelled: Mutex<Vec<SessionId>>,
    failure: Mutex<Option<CrampetError>>,
    listing_failure: Mutex<Option<CrampetError>>,
}

impl FakeLauncher {
    fn new() -> Arc<Self> {
        Arc::new(Self {
            session: SessionId::new(),
            requests: Mutex::default(),
            cancelled: Mutex::default(),
            failure: Mutex::default(),
            listing_failure: Mutex::default(),
        })
    }
}

#[async_trait]
impl RunLauncher for FakeLauncher {
    async fn launch(
        &self,
        _project: &Project,
        request: RunRequest,
    ) -> Result<SessionId, CrampetError> {
        if let Some(failure) = self.failure.lock().unwrap().clone() {
            return Err(failure);
        }
        self.requests.lock().unwrap().push(request);
        Ok(self.session)
    }

    async fn cancel(&self, session: &SessionId) {
        self.cancelled.lock().unwrap().push(*session);
    }

    async fn simulators(&self) -> Result<Vec<DeviceInfo>, CrampetError> {
        if let Some(failure) = self.listing_failure.lock().unwrap().clone() {
            return Err(failure);
        }
        Ok(vec![phone(), air()])
    }
}

#[tokio::test]
async fn reads_the_projects_environments_and_the_simulators_a_run_can_pick() {
    let mut model = RunSetupModel::new(FakeLauncher::new());

    model.open(with_environments(&["staging", "local"])).await;

    assert_eq!(model.environments, ["local", "staging"]);
    assert_eq!(model.environment, None);
    let names: Vec<&str> = model.devices.iter().map(|d| d.name.as_str()).collect();
    assert_eq!(names, ["iPhone 17", "iPhone Air"]);
    assert_eq!(model.pinned_model.as_deref(), Some("iPhone 17"));
    assert_eq!(model.device_title(), "iPhone 17");
}

#[tokio::test]
async fn the_only_environment_is_the_one_runs_use() {
    let mut model = RunSetupModel::new(FakeLauncher::new());

    model.open(with_environments(&["local"])).await;

    assert_eq!(model.environment.as_deref(), Some("local"));
}

#[tokio::test]
async fn starts_a_run_with_the_picked_environment_and_device() {
    let launcher = FakeLauncher::new();
    let mut model = RunSetupModel::new(launcher.clone());
    model.open(with_environments(&["local", "staging"])).await;
    model.environment = Some("staging".to_owned());
    model.device = Some(air().id);

    let session = model
        .start(vec![FlowId::new("auth.sign-in")], vec!["smoke".to_owned()])
        .await;

    assert_eq!(session, Some(launcher.session));
    let request = launcher.requests.lock().unwrap()[0].clone();
    assert_eq!(request.flows, [FlowId::new("auth.sign-in")]);
    assert_eq!(request.tags, ["smoke"]);
    assert_eq!(request.environment.as_deref(), Some("staging"));
    assert_eq!(request.device, Some(air().id));
    assert_eq!(request.trigger, Trigger::App);
    assert_eq!(request.heal, HealMode::Off);
    assert_eq!(model.device_title(), "iPhone Air");
}

#[tokio::test]
async fn the_screen_recording_switch_reaches_the_request() {
    let launcher = FakeLauncher::new();
    let mut model = RunSetupModel::new(launcher.clone());
    model.open(with_environments(&["local"])).await;
    assert!(model.record_screen);

    model.record_screen = false;
    model.start(Vec::new(), Vec::new()).await;

    assert_eq!(
        launcher.requests.lock().unwrap()[0].recording,
        Recording::Off
    );
}

#[tokio::test]
async fn a_run_records_its_screen_unless_the_switch_is_off() {
    let launcher = FakeLauncher::new();
    let mut model = RunSetupModel::new(launcher.clone());
    model.open(with_environments(&["local"])).await;

    model.start(Vec::new(), Vec::new()).await;

    assert_eq!(
        launcher.requests.lock().unwrap()[0].recording,
        Recording::Continuous
    );
}

#[tokio::test]
async fn a_run_that_doesnt_start_says_why() {
    let launcher = FakeLauncher::new();
    *launcher.failure.lock().unwrap() =
        Some(CrampetError::new(Code::InvalidArguments, "No value for X"));
    let mut model = RunSetupModel::new(launcher);
    model.open(with_environments(&["local"])).await;

    let session = model.start(Vec::new(), Vec::new()).await;

    assert_eq!(session, None);
    assert_eq!(
        model.start_failure.as_ref().map(|e| e.message.as_str()),
        Some("No value for X")
    );
    assert!(!model.is_starting);
}

#[tokio::test]
async fn a_run_needs_an_open_project() {
    let launcher = FakeLauncher::new();
    let mut model = RunSetupModel::new(launcher.clone());

    assert_eq!(model.start(Vec::new(), Vec::new()).await, None);
    assert!(launcher.requests.lock().unwrap().is_empty());
}

#[tokio::test]
async fn a_pick_that_no_longer_exists_is_dropped() {
    let mut model = RunSetupModel::new(FakeLauncher::new());
    model.open(with_environments(&["local", "staging"])).await;
    model.environment = Some("staging".to_owned());
    model.device = Some(DeviceId::new("gone"));

    model.open(with_environments(&["local", "qa"])).await;

    assert_eq!(model.environment, None);
    assert_eq!(model.device, None);
}

#[tokio::test]
async fn no_simulators_leaves_the_list_empty_and_says_why() {
    let launcher = FakeLauncher::new();
    *launcher.listing_failure.lock().unwrap() =
        Some(CrampetError::new(Code::DeviceNotFound, "None"));
    let mut model = RunSetupModel::new(launcher);

    model.open(with_environments(&["local"])).await;

    assert_eq!(model.devices, [] as [crampet_device::DeviceInfo; 0]);
    assert_eq!(
        model.devices_failure.as_ref().map(|e| e.code),
        Some(Code::DeviceNotFound)
    );
    assert_eq!(model.device_title(), "iPhone 17");
}

#[tokio::test]
async fn cancelling_stops_the_session() {
    let launcher = FakeLauncher::new();
    let model = RunSetupModel::new(launcher.clone());

    model.cancel(&launcher.session).await;

    assert_eq!(*launcher.cancelled.lock().unwrap(), [launcher.session]);
}
