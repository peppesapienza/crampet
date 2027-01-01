//! What the simulator suites share: the fixture on a real driver, and looking at its screen.

use std::collections::HashMap;
use std::future::Future;
use std::panic::AssertUnwindSafe;
use std::path::PathBuf;
use std::pin::Pin;
use std::sync::Arc;
use std::task::{Context, Poll};
use std::time::{Duration, Instant};

use crampet_device::{
    ActionOutcome, AppState, DeviceId, DeviceLifecycle, DeviceSpec, ElementAction, ElementNode,
    ElementQuery, ElementTarget, Snapshot, UiDriver,
};
use crampet_device_ios::{
    DriverBuild, DriverBuildProduct, DriverProcess, DriverProcessState, DriverSources, IosRules,
    SimctlLifecycle, XcodeBuildStrategy,
};
use crampet_driver_client::{DriverClient, HttpUiDriver};
use crampet_primitives::error::Code;
use crampet_primitives::{CrampetError, Platform};
use crampet_processes::ProcessRunner;
use crampet_projects::{Build, BuildStrategy, ProjectConfig};

pub const APP_ID: &str = "dev.crampet.fixtures.sampleapp";

/// Whether the E2E suites run: they are also `#[ignore]`d, so a plain run never builds Xcode
/// projects.
pub fn enabled() -> bool {
    std::env::var("CRAMPET_E2E").as_deref() == Ok("1")
}

pub fn device_spec() -> DeviceSpec {
    std::env::var("CRAMPET_E2E_DEVICE_ID").map_or_else(
        |_| DeviceSpec::model("iPhone 17", None),
        |id| DeviceSpec::id(DeviceId::new(id)),
    )
}

pub fn repo() -> PathBuf {
    DriverSources::compiled_checkout()
}

/// Where the suites build the driver and the fixture.
pub fn output() -> PathBuf {
    repo().join(".build/e2e-rust")
}

pub fn fixture() -> PathBuf {
    repo().join("fixtures/sample-ios-app")
}

/// Builds the target the fixture's `crampet.yaml` names, as `crampet build` would.
pub async fn fixture_build() -> Build {
    let yaml = std::fs::read_to_string(fixture().join(".crampet/crampet.yaml")).unwrap();
    let config = ProjectConfig::from_yaml_text(&yaml, None).unwrap();
    let target = config.targets.target(Platform::Ios).unwrap();
    XcodeBuildStrategy::new(output().join("builds"), ProcessRunner::default())
        .build(&target, &config.id, &fixture(), false)
        .await
        .unwrap()
}

/// The driver, built once per source change into `.build/e2e-rust/driver`.
pub async fn driver_build() -> DriverBuildProduct {
    DriverBuild::new(repo())
        .with_cache_root(output().join("driver"))
        .build(None)
        .await
        .unwrap()
}

pub fn driver_process(product: &DriverBuildProduct, device: &DeviceId, log: &str) -> DriverProcess {
    DriverProcess::new(&product.xctestrun, device.clone(), output().join(log))
}

/// Starts the driver, runs `body` with its client, and stops the driver however `body` ends.
pub async fn run_driver<T, F: Future<Output = Result<T, CrampetError>>>(
    driver: &DriverProcess,
    body: impl FnOnce(DriverClient) -> F,
) -> Result<T, CrampetError> {
    let Some(client) = driver.start().await? else {
        unreachable!("nothing else stops this driver");
    };
    // A failed assert would otherwise leave `xcodebuild` running, and the runtime's shutdown
    // waiting forever on the blocking task that reads its output.
    assert_eq!(driver.state(), DriverProcessState::Ready);
    let value = CatchUnwind(Box::pin(body(client))).await;
    driver.stop().await;
    assert_eq!(driver.state(), DriverProcessState::Stopped);
    value.unwrap_or_else(|panic| std::panic::resume_unwind(panic))
}

/// A future whose panic is returned, as `futures`' `catch_unwind`.
struct CatchUnwind<F>(Pin<Box<F>>);

impl<F: Future> Future for CatchUnwind<F> {
    type Output = std::thread::Result<F::Output>;

    fn poll(mut self: Pin<&mut Self>, context: &mut Context<'_>) -> Poll<Self::Output> {
        let future = self.0.as_mut();
        match std::panic::catch_unwind(AssertUnwindSafe(|| future.poll(context))) {
            Ok(Poll::Pending) => Poll::Pending,
            Ok(Poll::Ready(value)) => Poll::Ready(Ok(value)),
            Err(panic) => Poll::Ready(Err(panic)),
        }
    }
}

/// Polls `condition` every `every` until it holds or `within` passes; whether it held.
pub async fn wait_until<F: Future<Output = Result<bool, CrampetError>>>(
    within: Duration,
    every: Duration,
    mut condition: impl FnMut() -> F,
) -> Result<bool, CrampetError> {
    let deadline = Instant::now() + within;
    loop {
        if condition().await? {
            return Ok(true);
        }
        if Instant::now() >= deadline {
            return Ok(false);
        }
        tokio::time::sleep(every).await;
    }
}

/// Polls `value` every 100 ms until it gives something or `within` passes.
pub async fn poll<T, F: Future<Output = Result<Option<T>, CrampetError>>>(
    within: Duration,
    mut value: impl FnMut() -> F,
) -> Result<Option<T>, CrampetError> {
    let deadline = Instant::now() + within;
    loop {
        if let Some(found) = value().await? {
            return Ok(Some(found));
        }
        if Instant::now() >= deadline {
            return Ok(None);
        }
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
}

/// The fixture app on a simulator, with a driver that answers.
#[derive(Clone)]
pub struct Fixture {
    pub driver: Arc<HttpUiDriver>,
    pub client: DriverClient,
    pub device: DeviceId,
    /// The app, as built.
    pub app: PathBuf,
}

/// The first screen after signing in.
pub const SIGNED_IN: &[&str] = &["-crampetSkipLogin", "-crampetDisableAnimations"];
/// The welcome screen; signing in asks for a one-time code.
pub const SIGNED_OUT: &[&str] = &["-crampetDisableAnimations"];

type Steps = Pin<Box<dyn Future<Output = Result<(), CrampetError>>>>;

/// One behaviour, on an app launched for it.
pub struct Scenario {
    name: &'static str,
    arguments: &'static [&'static str],
    is_fresh_install: bool,
    steps: Box<dyn FnOnce(Fixture) -> Steps>,
}

impl Scenario {
    pub fn new<F: Future<Output = Result<(), CrampetError>> + 'static>(
        name: &'static str,
        arguments: &'static [&'static str],
        steps: impl FnOnce(Fixture) -> F + 'static,
    ) -> Self {
        Self {
            name,
            arguments,
            is_fresh_install: false,
            steps: Box::new(move |fixture| Box::pin(steps(fixture))),
        }
    }

    /// Uninstalls the app first, which makes its permissions "not determined" again.
    pub fn on_a_fresh_install(self) -> Self {
        Self {
            is_fresh_install: true,
            ..self
        }
    }

    /// Launches the app as the scenario asks, waits for it, and runs the steps.
    async fn run(self, fixture: Fixture) -> Result<(), CrampetError> {
        let lifecycle = SimctlLifecycle::new(ProcessRunner::default());
        if self.is_fresh_install {
            lifecycle.uninstall(APP_ID, &fixture.device).await?;
            lifecycle.install(&fixture.app, &fixture.device).await?;
        }
        let arguments: Vec<String> = self.arguments.iter().map(|&word| word.into()).collect();
        lifecycle
            .launch(APP_ID, &fixture.device, &arguments, &HashMap::new())
            .await?;
        // `simctl launch` returns before `XCTest` sees the app in the foreground.
        wait_for_state(&fixture.driver, AppState::Foreground).await?;
        (self.steps)(fixture).await
    }
}

/// Runs the scenarios one after another on one driver, whose start is most of what a simulator
/// test costs. One that fails doesn't stop the others; they're all reported at the end.
pub async fn run_on_one_driver(scenarios: Vec<Scenario>, log: &str) {
    let only = std::env::var("CRAMPET_E2E_SCENARIO").unwrap_or_default();
    let lifecycle = SimctlLifecycle::new(ProcessRunner::default());
    let device = lifecycle.boot(&device_spec(), &()).await.unwrap().info.id;
    let product = driver_build().await;
    let app = fixture_build().await.artifact;
    lifecycle.install(&app, &device).await.unwrap();

    let failures = run_driver(
        &driver_process(&product, &device, log),
        |client| async move {
            let fixture = Fixture {
                driver: Arc::new(HttpUiDriver::new(client.clone(), IosRules)),
                client,
                device,
                app,
            };
            let mut failures = Vec::new();
            for scenario in scenarios {
                let name = scenario.name;
                if !name.contains(&only) {
                    continue;
                }
                let start = Instant::now();
                let failure = match CatchUnwind(Box::pin(scenario.run(fixture.clone()))).await {
                    Ok(Ok(())) => None,
                    Ok(Err(error)) => Some(format!("{name}: {error:#}")),
                    // The panic's message is already in the output.
                    Err(_) => Some(format!("{name}: panicked")),
                };
                let outcome = if failure.is_some() { "FAIL" } else { "ok" };
                println!("▸ {outcome:4} {name} in {:?}", start.elapsed());
                failures.extend(failure);
            }
            Ok(failures)
        },
    )
    .await
    .unwrap();
    assert!(failures.is_empty(), "{failures:#?}");
}

pub fn element(query: ElementQuery) -> ElementTarget {
    ElementTarget::Element {
        query,
        expected_frame: None,
    }
}

pub fn id(identifier: &str) -> ElementTarget {
    element(ElementQuery::identifier(identifier))
}

pub fn button(label: &str) -> ElementTarget {
    element(ElementQuery::label(label).native_type("button"))
}

pub async fn act(
    driver: &HttpUiDriver,
    action: ElementAction,
    target: &ElementTarget,
) -> Result<ActionOutcome, CrampetError> {
    act_within(driver, action, target, Duration::from_secs(10)).await
}

pub async fn act_within(
    driver: &HttpUiDriver,
    action: ElementAction,
    target: &ElementTarget,
    timeout: Duration,
) -> Result<ActionOutcome, CrampetError> {
    driver.act(&action, target, APP_ID, timeout).await
}

pub async fn tap(
    driver: &HttpUiDriver,
    target: &ElementTarget,
) -> Result<ActionOutcome, CrampetError> {
    act(driver, ElementAction::Tap, target).await
}

/// Replaces what `target` holds with `text`.
pub async fn fill(
    driver: &HttpUiDriver,
    target: &ElementTarget,
    text: &str,
) -> Result<(), CrampetError> {
    let replacing = ElementAction::TypeText {
        text: text.into(),
        replace: true,
    };
    act(driver, replacing, target).await.map(drop)
}

pub async fn snapshot(driver: &HttpUiDriver) -> Result<Snapshot, CrampetError> {
    driver.snapshot(APP_ID, 0, true).await
}

pub fn node<'a>(snapshot: &'a Snapshot, identifier: &str) -> Option<&'a ElementNode> {
    snapshot
        .root
        .pre_order()
        .into_iter()
        .find(|node| node.identifier.as_deref() == Some(identifier))
}

pub async fn find(
    driver: &HttpUiDriver,
    identifier: &str,
) -> Result<Option<ElementNode>, CrampetError> {
    Ok(node(&snapshot(driver).await?, identifier).cloned())
}

/// The element with `identifier`, once a snapshot shows it (up to 10 s).
pub async fn wait_for(
    driver: &HttpUiDriver,
    identifier: &str,
) -> Result<ElementNode, CrampetError> {
    poll(Duration::from_secs(10), || find(driver, identifier))
        .await?
        .ok_or_else(|| {
            CrampetError::new(Code::TargetNotFound, format!("{identifier} never showed"))
        })
}

/// Waits up to 10 s for the element with `identifier` to have this label.
pub async fn wait_for_label(
    driver: &HttpUiDriver,
    identifier: &str,
    label: &str,
) -> Result<(), CrampetError> {
    let mut last = None;
    let deadline = Instant::now() + Duration::from_secs(10);
    while Instant::now() < deadline {
        last = find(driver, identifier).await?.and_then(|node| node.label);
        if last.as_deref() == Some(label) {
            return Ok(());
        }
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
    Err(CrampetError::new(
        Code::TargetNotFound,
        format!("{identifier} shows {last:?}, never {label:?}"),
    ))
}

pub async fn wait_for_state(driver: &HttpUiDriver, state: AppState) -> Result<(), CrampetError> {
    let reached = wait_until(
        Duration::from_secs(10),
        Duration::from_millis(100),
        || async { Ok(driver.app_state(APP_ID).await? == state) },
    )
    .await?;
    if reached {
        return Ok(());
    }
    Err(CrampetError::new(
        Code::AppNotRunning,
        format!("{APP_ID} never got to {state:?}"),
    ))
}
