//! Folders, projects and engines for Engine's tests, each new and in the temporary directory,
//! and fakes of every adapter.

#![allow(
    dead_code,
    reason = "also built into crampet-app's tests and the e2e suites, which each use a part"
)]

use std::collections::{BTreeMap, HashMap};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, SystemTime};

use async_trait::async_trait;
use crampet_device::{
    ActionOutcome, BootedDevice, CrashReport, DeviceClaim, DeviceId, DeviceInfo, DeviceLifecycle,
    DeviceRecording, DeviceSettings, DeviceSpec, DeviceState, DriverAddress, DriverLauncher,
    ElementAction, ElementTarget, HeldDevices, LaunchedDriver, LogLine, OsVersion, SessionTiming,
    Snapshot, UiDriver,
};
use crampet_device_test_support::{ScreenOnlyDriver, ui_driver};
use crampet_engine::session_event::{SessionEntry, SessionEvent};
use crampet_engine::{Adapters, Engine, EngineConfiguration, EventStream, PlatformAdapters};

use crampet_primitives::error::Code;
use crampet_primitives::{
    CrampetError, Keyword, Permission, ProjectId, Secret, SecretRedaction, permission,
};
use crampet_projects::config::Container;
use crampet_projects::{AppTarget, Build, BuildStrategy, XcodeApp, XcodeProjectReader};
use tokio::sync::watch;

pub mod flows;
pub mod runs;

pub const PROJECT_ID: &str = "3F2504E0-4F89-41D3-9A0C-0305E82C3301";

pub fn folder() -> PathBuf {
    let folder = std::env::temp_dir().join(format!(
        "crampet-engine-{}",
        uuid::Uuid::new_v4().to_string().to_uppercase()
    ));
    fs::create_dir_all(&folder).unwrap();
    folder
}

/// An engine with a store of its own, so tests never touch the machine's.
pub fn engine(environment: &[(&str, &str)]) -> Engine {
    engine_on_host(configuration(environment))
}

/// This host's adapters, but no agent can start: only a live suite builds `Engine::new`.
pub fn engine_on_host(configuration: EngineConfiguration) -> Engine {
    let adapters = Adapters::live(&configuration).without_agents();
    Engine::with_adapters(configuration, adapters)
}

pub fn configuration(environment: &[(&str, &str)]) -> EngineConfiguration {
    EngineConfiguration::new(
        folder().join("store"),
        environment
            .iter()
            .map(|(name, value)| ((*name).to_owned(), (*value).to_owned()))
            .collect(),
    )
}

/// A scripted screen changes at once or never, so there's nothing to wait the real time for.
const QUICK: SessionTiming = SessionTiming {
    action_timeout: Duration::from_millis(500),
    settle_timeout: Duration::from_millis(150),
    poll_interval: Duration::from_millis(10),
    reuse_window: Duration::from_millis(300),
};

/// An engine with a store of its own and these adapters.
pub fn engine_with(adapters: Adapters) -> Engine {
    Engine::with_adapters(configuration(&[]), adapters)
}

/// A new project whose `crampet.yaml` declares `staging`, with `env/staging.env` holding
/// `staging`, if any, and these flow files, by path under `.crampet/flows/`.
pub fn project(staging: Option<&str>, flows: &BTreeMap<String, String>) -> PathBuf {
    let project = folder();
    let directory = project.join(".crampet");
    fs::create_dir_all(directory.join("env")).unwrap();
    fs::write(
        directory.join("crampet.yaml"),
        format!(
            "crampet: 0
project:
  id: {PROJECT_ID}
targets:
  ios: {{ project: App.xcodeproj, scheme: App, bundleId: com.example.app }}
environments:
  staging:
    vars: [TEST_USER_EMAIL, API_HOST]
    secrets: [TEST_USER_PASSWORD, PIN]
"
        ),
    )
    .unwrap();
    if let Some(staging) = staging {
        fs::write(directory.join("env/staging.env"), staging).unwrap();
    }
    for (path, text) in flows {
        let file = directory.join("flows").join(path);
        fs::create_dir_all(file.parent().unwrap()).unwrap();
        fs::write(file, text).unwrap();
    }
    project
}

/// Every entry of a stream, failing the test on an error.
pub async fn collect(mut stream: EventStream) -> Vec<SessionEntry> {
    let mut entries = Vec::new();
    while let Some(entry) = stream.next().await {
        entries.push(entry.unwrap());
    }
    entries
}

/// One line per event, for comparing a session's events at a glance.
pub fn summary(event: &SessionEvent) -> String {
    match event {
        SessionEvent::StateChanged { state, error } => format!(
            "state {}{}",
            state.as_str(),
            error
                .as_ref()
                .map_or_else(String::new, |e| format!(" {}", e.code.as_str()))
        ),
        SessionEvent::RunStarted { setup, flows, .. } => format!(
            "runStarted {} {} {} {} {} [{}]",
            setup.device_name,
            setup.os_name,
            setup.os_version,
            setup.locale,
            setup.build.as_deref().unwrap_or("-"),
            flows
                .iter()
                .map(|flow| flow.id.to_string())
                .collect::<Vec<_>>()
                .join(", ")
        ),
        SessionEvent::RunSelected { flows, skipped } => format!(
            "selected [{}] skipped [{}]",
            flows
                .iter()
                .map(ToString::to_string)
                .collect::<Vec<_>>()
                .join(", "),
            skipped
                .iter()
                .map(|s| format!("{} ({})", s.flow_id, s.environments.join(", ")))
                .collect::<Vec<_>>()
                .join(", ")
        ),
        SessionEvent::RunFlowStarted { flow_id } => format!("flow {flow_id}"),
        SessionEvent::RunStepStarted { path, flow_id, .. } => format!("step {flow_id} {path}"),
        SessionEvent::RunStepResult { step } => format!(
            "result {} {} {}",
            step.flow_id,
            step.path,
            serde_json::to_value(step.status).unwrap().as_str().unwrap()
        ),
        SessionEvent::ArtifactCreated { path } => format!("artifact {path}"),
        SessionEvent::RunFlowFinished { result } => format!(
            "finished {} {}",
            result.flow_id,
            serde_json::to_value(result.status)
                .unwrap()
                .as_str()
                .unwrap()
        ),
        SessionEvent::Log { level, message } => format!("{} {message}", level.as_str()),
        other => format!("{other:?}"),
    }
}

/// Calls to fakes, in the order they happened.
#[derive(Debug, Default)]
pub struct CallLog(Mutex<Vec<String>>);

impl CallLog {
    pub fn entries(&self) -> Vec<String> {
        self.0
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clone()
    }

    pub fn note(&self, call: impl Into<String>) {
        self.0
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .push(call.into());
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BuildCall {
    pub target: AppTarget,
    pub project: ProjectId,
    pub root: PathBuf,
    pub force: bool,
}

/// Builds nothing: returns a `.app` path under the root and records each call.
pub struct FakeBuildStrategy {
    calls: Mutex<Vec<BuildCall>>,
    failure: Option<CrampetError>,
    fails_next: AtomicBool,
    gate: watch::Sender<bool>,
    fingerprint: Mutex<String>,
}

impl FakeBuildStrategy {
    /// `failure` is what every build throws; a `gated` build waits for `release`.
    pub fn new(failure: Option<CrampetError>, gated: bool) -> Self {
        Self {
            calls: Mutex::new(Vec::new()),
            failure,
            fails_next: AtomicBool::new(false),
            gate: watch::Sender::new(!gated),
            fingerprint: Mutex::new("0123456789abcdef".to_owned()),
        }
    }

    pub fn received(&self) -> Vec<BuildCall> {
        self.calls
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clone()
    }

    pub fn fail_next(&self) {
        self.fails_next.store(true, Ordering::SeqCst);
    }

    pub fn release(&self) {
        self.gate.send_replace(true);
    }

    /// Makes later builds another build of the app.
    pub fn change_app(&self) {
        "fedcba9876543210".clone_into(
            &mut self
                .fingerprint
                .lock()
                .unwrap_or_else(PoisonError::into_inner),
        );
    }
}

impl Default for FakeBuildStrategy {
    fn default() -> Self {
        Self::new(None, false)
    }
}

#[async_trait]
impl BuildStrategy for FakeBuildStrategy {
    async fn build(
        &self,
        target: &AppTarget,
        project: &ProjectId,
        root: &Path,
        force: bool,
    ) -> Result<Build, CrampetError> {
        let mut gate = self.gate.subscribe();
        let _ = gate.wait_for(|open| *open).await;
        self.calls
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .push(BuildCall {
                target: target.clone(),
                project: project.clone(),
                root: root.to_owned(),
                force,
            });
        if let Some(failure) = &self.failure {
            return Err(failure.clone());
        }
        if self.fails_next.swap(false, Ordering::SeqCst) {
            return Err(CrampetError::new(Code::BuildFailed, "It doesn't compile"));
        }
        Ok(Build {
            target: target.clone(),
            fingerprint: self
                .fingerprint
                .lock()
                .unwrap_or_else(PoisonError::into_inner)
                .clone(),
            artifact: root.join("Build/App.app"),
            created_at: SystemTime::now(),
        })
    }
}

/// Every container's schemes are the keys of `apps`, each building its apps.
#[derive(Debug, Clone, Default)]
pub struct FakeXcode {
    pub apps: BTreeMap<String, Vec<XcodeApp>>,
}

#[async_trait]
impl XcodeProjectReader for FakeXcode {
    async fn schemes(&self, _: &Container, _: &Path) -> Result<Vec<String>, CrampetError> {
        Ok(self.apps.keys().cloned().collect())
    }

    async fn apps(
        &self,
        scheme: &str,
        _: &Container,
        _: &Path,
    ) -> Result<Vec<XcodeApp>, CrampetError> {
        Ok(self.apps.get(scheme).cloned().unwrap_or_default())
    }
}

/// An available, shut-down simulator.
pub fn simulator(name: &str, version: &str) -> DeviceInfo {
    DeviceInfo {
        id: DeviceId::new(format!("{name} {version}")),
        name: name.to_owned(),
        model: name.to_owned(),
        os_name: "iOS".to_owned(),
        os_version: OsVersion::parse(version).unwrap(),
        state: DeviceState::Shutdown,
        is_available: true,
    }
}

/// Builds and starts no driver.
pub struct NoDrivers;

fn no_driver<T>() -> Result<T, CrampetError> {
    Err(CrampetError::new(
        Code::Unsupported,
        "NoDrivers has no driver",
    ))
}

#[async_trait]
impl DriverLauncher for NoDrivers {
    async fn build(&self) -> Result<PathBuf, CrampetError> {
        no_driver()
    }

    async fn start(
        &self,
        _: &Path,
        _: &DeviceId,
        _: Arc<dyn DeviceClaim>,
        _: &Path,
        _: &SecretRedaction,
    ) -> Result<Box<dyn LaunchedDriver>, CrampetError> {
        no_driver()
    }

    fn connect(&self, _: &DriverAddress) -> Arc<dyn UiDriver> {
        unreachable!("no driver starts")
    }
}

/// Every driver start ended in a stop (a second one is harmless), or was dropped half-way:
/// nothing is left running.
pub fn assert_nothing_left_running(log: &[String]) {
    let count = |prefix: &str| log.iter().filter(|call| call.starts_with(prefix)).count();
    assert!(
        count("startDriver") <= count("stopDriver") + count("abortDriverStart"),
        "{log:?}"
    );
}

/// Fakes of every adapter: these simulators, this Xcode project's apps, and these builds.
pub fn fake_adapters(
    simulators: Vec<DeviceInfo>,
    apps: BTreeMap<String, Vec<XcodeApp>>,
    builds: Arc<FakeBuildStrategy>,
) -> Adapters {
    let devices = Arc::new(FakeLifecycle::new(
        Arc::new(CallLog::default()),
        Some(simulators),
    ));
    Adapters::ios(
        PlatformAdapters {
            builds,
            devices,
            drivers: Arc::new(NoDrivers),
        },
        FakeXcode { apps },
    )
}

/// Adapters for run sessions without Xcode or a simulator: builds that succeed at once (or
/// fail, or wait for `builds.release()`), one booted "iPhone 17", and a driver that is `ui` and
/// logs that it typed `typed`.
pub struct FakePlatform {
    pub builds: Arc<FakeBuildStrategy>,
    pub device: Arc<FakeLifecycle>,
    pub drivers: Arc<FakeDrivers>,
    calls: Arc<CallLog>,
}

impl FakePlatform {
    pub fn new(
        ui: Arc<dyn UiDriver>,
        build_failure: Option<CrampetError>,
        gated: bool,
        typed: Option<&str>,
    ) -> Self {
        let calls = Arc::new(CallLog::default());
        Self {
            builds: Arc::new(FakeBuildStrategy::new(build_failure, gated)),
            device: Arc::new(FakeLifecycle::new(Arc::clone(&calls), None)),
            drivers: Arc::new(FakeDrivers {
                ui,
                log: Arc::clone(&calls),
                typed: typed.map(str::to_owned),
                start_gate: watch::Sender::new(true),
                start_failure: Mutex::new(None),
                is_stuck: Arc::default(),
                starts: AtomicUsize::new(0),
                doomed: Mutex::new(None),
                restarts: Mutex::new(Restarts::Start),
                latest_ui: Mutex::new(None),
            }),
            calls,
        }
    }

    pub fn adapters(&self) -> Adapters {
        Adapters::ios(
            PlatformAdapters {
                builds: self.builds.clone(),
                devices: self.device.clone(),
                drivers: self.drivers.clone(),
            },
            FakeXcode::default(),
        )
        .with_timing(QUICK)
    }

    /// The driver's and the device's calls that change something, in order.
    pub fn log(&self) -> Vec<String> {
        self.calls.entries()
    }

    /// The log itself, for a fake that behaves by what has happened so far.
    pub fn calls(&self) -> Arc<CallLog> {
        Arc::clone(&self.calls)
    }
}

/// A driver that is `ui`.
pub struct FakeDrivers {
    ui: Arc<dyn UiDriver>,
    log: Arc<CallLog>,
    typed: Option<String>,
    start_gate: watch::Sender<bool>,
    start_failure: Mutex<Option<CrampetError>>,
    is_stuck: Arc<AtomicBool>,
    starts: AtomicUsize,
    /// How the first drivers stop, and how many of them do.
    doomed: Mutex<Option<(Stops, usize)>>,
    restarts: Mutex<Restarts>,
    /// The last one started, which `connect` reaches.
    latest_ui: Mutex<Option<Arc<dyn UiDriver>>>,
}

/// How a driver stops serving, at its first request.
#[derive(Debug, Clone, Copy)]
pub enum Stops {
    /// Its process exits.
    Exiting,
    /// Its process stays, as `xcodebuild` does for a while after its test runner dies.
    NotAnswering,
}

/// What every start after the first does.
#[derive(Debug, Clone)]
pub enum Restarts {
    Start,
    Fail(CrampetError),
    Hang,
}

impl FakeDrivers {
    /// Makes the first `drivers` that start stop serving, each at its first request.
    pub fn stop_in_use(&self, stops: Stops, drivers: usize) {
        *self.doomed.lock().unwrap_or_else(PoisonError::into_inner) = Some((stops, drivers));
    }

    pub fn on_restart(&self, restarts: Restarts) {
        *self.restarts.lock().unwrap_or_else(PoisonError::into_inner) = restarts;
    }

    /// Makes every `start` wait for `release_start`.
    pub fn hold_start(&self) {
        self.start_gate.send_replace(false);
    }

    pub fn release_start(&self) {
        self.start_gate.send_replace(true);
    }

    /// Makes the drivers started so far stop answering, though they still run.
    pub fn get_stuck(&self) {
        self.is_stuck.store(true, Ordering::SeqCst);
    }

    /// Makes every `start` fail, once released.
    pub fn fail_start(&self, failure: CrampetError) {
        *self
            .start_failure
            .lock()
            .unwrap_or_else(PoisonError::into_inner) = Some(failure);
    }
}

/// Notes `abortDriverStart` unless it's defused: a start that was dropped before it ended.
struct StartInProgress<'a>(Option<&'a CallLog>);

impl Drop for StartInProgress<'_> {
    fn drop(&mut self) {
        if let Some(log) = self.0 {
            log.note("abortDriverStart");
        }
    }
}

#[async_trait]
impl DriverLauncher for FakeDrivers {
    async fn build(&self) -> Result<PathBuf, CrampetError> {
        self.log.note("buildDriver");
        Ok(PathBuf::from("/drivers/CrampetDriver.xctestrun"))
    }

    /// Writes `typed` to the driver's log, as `XCTest` logs a typed text.
    async fn start(
        &self,
        _: &Path,
        device: &DeviceId,
        _: Arc<dyn DeviceClaim>,
        log: &Path,
        redaction: &SecretRedaction,
    ) -> Result<Box<dyn LaunchedDriver>, CrampetError> {
        self.log.note(format!("startDriver {device}"));
        let mut in_progress = StartInProgress(Some(&self.log));
        let _ = self.start_gate.subscribe().wait_for(|open| *open).await;
        in_progress.0 = None;
        let failure = self
            .start_failure
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clone();
        if let Some(failure) = failure {
            return Err(failure);
        }
        let earlier = self.starts.fetch_add(1, Ordering::SeqCst);
        if earlier > 0 {
            let restarts = self
                .restarts
                .lock()
                .unwrap_or_else(PoisonError::into_inner)
                .clone();
            match restarts {
                Restarts::Start => {}
                Restarts::Fail(failure) => return Err(failure),
                Restarts::Hang => {
                    let _aborted = StartInProgress(Some(&self.log));
                    std::future::pending::<()>().await;
                }
            }
        }
        write_typed(self.typed.as_deref(), log, redaction);
        let doomed = *self.doomed.lock().unwrap_or_else(PoisonError::into_inner);
        let is_gone = Arc::new(AtomicBool::new(false));
        let (ui, stops) = match doomed {
            Some((stops, drivers)) if earlier < drivers => (
                ui_driver(&Arc::new(Vanishing(Arc::clone(&is_gone)))),
                Some(stops),
            ),
            _ => (Arc::clone(&self.ui), None),
        };
        *self
            .latest_ui
            .lock()
            .unwrap_or_else(PoisonError::into_inner) = Some(Arc::clone(&ui));
        Ok(Box::new(FakeDriver {
            ui,
            log: Arc::clone(&self.log),
            typed: self.typed.clone(),
            is_stuck: Arc::clone(&self.is_stuck),
            is_gone,
            stops,
        }))
    }

    fn connect(&self, address: &DriverAddress) -> Arc<dyn UiDriver> {
        assert_eq!(*address, driver_address());
        let latest = self
            .latest_ui
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        Arc::clone(latest.as_ref().expect("a driver has started"))
    }
}

/// Where every `FakeDriver` says it answers.
fn driver_address() -> DriverAddress {
    DriverAddress {
        port: 1,
        token: Secret::new("token".to_owned()),
    }
}

fn write_typed(typed: Option<&str>, log: &Path, redaction: &SecretRedaction) {
    if let Some(typed) = typed {
        fs::create_dir_all(log.parent().unwrap()).unwrap();
        fs::write(
            log,
            redaction.redacting(&format!("Type '{typed}' into Application\n")),
        )
        .unwrap();
    }
}

pub struct FakeDriver {
    ui: Arc<dyn UiDriver>,
    log: Arc<CallLog>,
    typed: Option<String>,
    is_stuck: Arc<AtomicBool>,
    is_gone: Arc<AtomicBool>,
    stops: Option<Stops>,
}

/// The UI of a driver that stops at its first request.
struct Vanishing(Arc<AtomicBool>);

impl Vanishing {
    fn gone<T>(&self) -> Result<T, CrampetError> {
        self.0.store(true, Ordering::SeqCst);
        Err(CrampetError::new(
            Code::DriverUnavailable,
            "Can't reach the driver",
        ))
    }
}

#[async_trait]
impl ScreenOnlyDriver for Vanishing {
    async fn snapshot(&self, _: &str, _: u64, _: bool) -> Result<Snapshot, CrampetError> {
        self.gone()
    }

    async fn act(
        &self,
        _: &ElementAction,
        _: &ElementTarget,
        _: &str,
        _: Duration,
    ) -> Result<ActionOutcome, CrampetError> {
        self.gone()
    }
}

#[async_trait]
impl LaunchedDriver for FakeDriver {
    fn ui(&self) -> Arc<dyn UiDriver> {
        Arc::clone(&self.ui)
    }

    fn address(&self) -> Option<DriverAddress> {
        Some(driver_address())
    }

    async fn has_exited(&self) -> bool {
        matches!(self.stops, Some(Stops::Exiting)) && self.is_gone.load(Ordering::SeqCst)
    }

    async fn answers(&self) -> bool {
        !self.is_stuck.load(Ordering::SeqCst) && !self.is_gone.load(Ordering::SeqCst)
    }

    fn log_to(&self, log: Option<(&Path, &SecretRedaction)>) -> Result<(), CrampetError> {
        let Some((log, redaction)) = log else {
            self.log.note("restDriver");
            return Ok(());
        };
        self.log.note("reuseDriver");
        write_typed(self.typed.as_deref(), log, redaction);
        Ok(())
    }

    async fn stop(&self) {
        self.log.note("stopDriver");
    }
}

/// One booted "iPhone 17" on iOS 27.0, `sim-1`, whose screenshots are four bytes; with
/// `devices`, a machine with those simulators (`FakeSimulators`), where only `list` works.
pub struct FakeLifecycle {
    log: Arc<CallLog>,
    devices: Option<Vec<DeviceInfo>>,
    boot_failure: Mutex<Option<CrampetError>>,
    install_gate: watch::Sender<bool>,
    install_failure: Mutex<Option<CrampetError>>,
    crash: Mutex<Option<CrashReport>>,
}

impl FakeLifecycle {
    fn new(log: Arc<CallLog>, devices: Option<Vec<DeviceInfo>>) -> Self {
        Self {
            log,
            devices,
            boot_failure: Mutex::new(None),
            install_gate: watch::Sender::new(true),
            install_failure: Mutex::new(None),
            crash: Mutex::new(None),
        }
    }

    /// Every crash report asked for is `report`.
    pub fn crash(&self, report: CrashReport) {
        *self.crash.lock().unwrap_or_else(PoisonError::into_inner) = Some(report);
    }

    /// Makes every `boot` fail.
    pub fn fail_boot(&self, failure: CrampetError) {
        *self
            .boot_failure
            .lock()
            .unwrap_or_else(PoisonError::into_inner) = Some(failure);
    }

    /// Makes every `install` wait for `release_install`.
    pub fn hold_install(&self) {
        self.install_gate.send_replace(false);
    }

    pub fn release_install(&self) {
        self.install_gate.send_replace(true);
    }

    /// Makes every `install` fail, once released.
    pub fn fail_install(&self, failure: CrampetError) {
        *self
            .install_failure
            .lock()
            .unwrap_or_else(PoisonError::into_inner) = Some(failure);
    }
}

pub fn sim_1() -> DeviceId {
    DeviceId::new("sim-1")
}

fn booted_device() -> DeviceInfo {
    DeviceInfo {
        id: sim_1(),
        name: "iPhone 17".to_owned(),
        model: "iPhone 17".to_owned(),
        os_name: "iOS".to_owned(),
        os_version: OsVersion::new(vec![27, 0]),
        state: DeviceState::Booted,
        is_available: true,
    }
}

pub struct Recording(PathBuf);

#[async_trait]
impl DeviceRecording for Recording {
    fn file(&self) -> &Path {
        &self.0
    }

    async fn stop(&self) -> Result<(), CrampetError> {
        Ok(())
    }
}

impl FakeLifecycle {
    fn only_lists(&self) -> Result<(), CrampetError> {
        if self.devices.is_some() {
            return Err(CrampetError::new(
                Code::Unsupported,
                "FakeSimulators only lists devices",
            ));
        }
        Ok(())
    }
}

#[async_trait]
impl DeviceLifecycle for FakeLifecycle {
    async fn list(&self) -> Result<Vec<DeviceInfo>, CrampetError> {
        Ok(self
            .devices
            .clone()
            .unwrap_or_else(|| vec![booted_device()]))
    }

    async fn boot(
        &self,
        spec: &DeviceSpec,
        held: &dyn HeldDevices,
    ) -> Result<BootedDevice, CrampetError> {
        self.only_lists()?;
        self.log.note(format!("boot {spec} in {}", spec.locale));
        let failure = self
            .boot_failure
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clone();
        if let Some(failure) = failure {
            return Err(failure);
        }
        if spec.id.as_ref().is_some_and(|id| *id != sim_1()) {
            return Err(CrampetError::new(
                Code::DeviceNotFound,
                format!("No simulator {spec}"),
            ));
        }
        Ok(BootedDevice {
            info: booted_device(),
            claim: held.take(&sim_1()).await.unwrap_or_else(|| Arc::new(())),
            services_off: spec.services_off.clone(),
        })
    }

    async fn claim(&self, _: &DeviceId) -> Result<Arc<dyn DeviceClaim>, CrampetError> {
        Ok(Arc::new(()))
    }

    async fn delete_created(&self) -> Result<Vec<DeviceInfo>, CrampetError> {
        self.only_lists()?;
        Ok(Vec::new())
    }

    async fn shutdown(&self, _: &DeviceId) -> Result<(), CrampetError> {
        self.only_lists()
    }

    async fn install(&self, artifact: &Path, _: &DeviceId) -> Result<(), CrampetError> {
        self.only_lists()?;
        let _ = self.install_gate.subscribe().wait_for(|open| *open).await;
        let failure = self
            .install_failure
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clone();
        if let Some(failure) = failure {
            return Err(failure);
        }
        self.log.note(format!(
            "install {}",
            artifact.file_name().unwrap().to_string_lossy()
        ));
        Ok(())
    }

    async fn uninstall(&self, app_id: &str, _: &DeviceId) -> Result<(), CrampetError> {
        self.only_lists()?;
        self.log.note(format!("uninstall {app_id}"));
        Ok(())
    }

    async fn launch(
        &self,
        _: &str,
        _: &DeviceId,
        _: &[String],
        _: &HashMap<String, String>,
    ) -> Result<(), CrampetError> {
        self.only_lists()
    }

    async fn terminate(&self, _: &str, _: &DeviceId) -> Result<(), CrampetError> {
        self.only_lists()
    }

    async fn open_url(&self, _: &str, _: &DeviceId) -> Result<(), CrampetError> {
        self.only_lists()
    }

    async fn screenshot(&self, _: &DeviceId) -> Result<Vec<u8>, CrampetError> {
        self.only_lists()?;
        Ok(vec![0x89, 0x50, 0x4E, 0x47])
    }

    async fn prepare(&self, _: &DeviceId, _: &DeviceSettings) -> Result<(), CrampetError> {
        self.only_lists()
    }

    async fn set_permission(
        &self,
        _: Permission,
        _: permission::State,
        _: &str,
        _: &DeviceId,
    ) -> Result<(), CrampetError> {
        self.only_lists()
    }

    async fn start_video(
        &self,
        _: &DeviceId,
        file: &Path,
    ) -> Result<Box<dyn DeviceRecording>, CrampetError> {
        self.only_lists()?;
        Ok(Box::new(Recording(file.to_owned())))
    }

    async fn app_logs(
        &self,
        _: &str,
        _: &DeviceId,
        _: SystemTime,
    ) -> Result<Vec<LogLine>, CrampetError> {
        self.only_lists()?;
        Ok(Vec::new())
    }

    async fn crash_reports(
        &self,
        _: &str,
        _: &DeviceId,
        _: SystemTime,
    ) -> Result<Vec<CrashReport>, CrampetError> {
        self.only_lists()?;
        Ok(Vec::new())
    }

    async fn crash_report(
        &self,
        _: &str,
        _: &DeviceId,
        _: SystemTime,
    ) -> Result<Option<CrashReport>, CrampetError> {
        self.only_lists()?;
        Ok(self
            .crash
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clone())
    }
}
