//! What the simulator suites share: Swift's `E2E` (`Tests/DeviceIOSTests/Support/E2E.swift`).
#![allow(dead_code)] // Each test binary uses its own part.

use std::collections::HashMap;
use std::future::Future;
use std::panic::AssertUnwindSafe;
use std::path::PathBuf;
use std::pin::Pin;
use std::task::{Context, Poll};
use std::time::{Duration, Instant};

use crampet_device::{DeviceId, DeviceLifecycle, DeviceSettings, DeviceSpec};
use crampet_device_ios::{
    DriverBuild, DriverBuildProduct, DriverProcess, DriverSources, SimctlLifecycle,
    XcodeBuildStrategy,
};
use crampet_driver_api::commands::AppStateCommand;
use crampet_driver_api::{AppPayload, AppState};
use crampet_driver_client::DriverClient;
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

/// `.build/e2e-rust`: the Swift suites' `.build/e2e` would share their driver cache and builds.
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
    let value = CatchUnwind(Box::pin(body(client))).await;
    driver.stop().await;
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

/// Boots the device, applies `settings`, installs (first uninstalling with `reinstall`) and
/// launches the fixture app, starts the driver, waits for the foreground, and runs `body`. The
/// driver logs to `.build/e2e-rust/driver-<test>.log`.
pub async fn with_fixture<F: Future<Output = Result<(), CrampetError>>>(
    arguments: &[&str],
    reinstall: bool,
    settings: Option<DeviceSettings>,
    test: &str,
    body: impl FnOnce(DriverClient, DeviceId) -> F,
) {
    let lifecycle = SimctlLifecycle::new(ProcessRunner::default());
    let device = lifecycle.boot(&device_spec()).await.unwrap().id;
    if let Some(settings) = settings {
        lifecycle.prepare(&device, &settings).await.unwrap();
    }
    let product = driver_build().await;
    if reinstall {
        let _ = lifecycle.uninstall(APP_ID, &device).await;
    }
    lifecycle
        .install(&fixture_build().await.artifact, &device)
        .await
        .unwrap();
    let arguments: Vec<String> = arguments.iter().map(|&argument| argument.into()).collect();
    lifecycle
        .launch(APP_ID, &device, &arguments, &HashMap::new())
        .await
        .unwrap();

    let driver = driver_process(&product, &device, &format!("driver-{test}.log"));
    run_driver(&driver, |client| async move {
        let foreground = wait_until(
            Duration::from_secs(10),
            Duration::from_millis(100),
            || async {
                let status = client
                    .send(AppStateCommand, AppPayload::new(APP_ID), None)
                    .await?;
                Ok(status.state == AppState::Foreground)
            },
        )
        .await?;
        assert!(foreground, "the fixture app didn't reach the foreground");
        body(client, device).await
    })
    .await
    .unwrap();
}
