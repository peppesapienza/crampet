//! `DeviceIOSE2ETests`, `XcodeBuildStrategyE2ETests` and `XcodebuildProjectReaderE2ETests`: the
//! host-side iOS stack against a real simulator and Xcode. Ignored, and skipped unless
//! `CRAMPET_E2E=1`; nextest runs them one at a time (`.config/nextest.toml`):
//!
//!     CRAMPET_E2E=1 cargo nextest run -p crampet-device-ios --test e2e --run-ignored all
//!
//! `CRAMPET_E2E_DEVICE_ID` (a UDID) picks the simulator, else an "iPhone 17".
#![cfg(target_os = "macos")]

use std::collections::HashMap;
use std::future::Future;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::{Duration, Instant, SystemTime};

use crampet_device::{
    DeviceId, DeviceLifecycle, DeviceSession, DeviceSettings, DeviceSpec, ElementNode,
};
use crampet_device_ios::{
    DriverBuild, DriverBuildProduct, DriverProcess, DriverProcessState, DriverSources, IosRules,
    SimctlLifecycle, XcodeBuildStrategy, XcodebuildProjectReader,
};
use crampet_driver_api::commands::{
    self, ActCommand, AlertCommand, AppStateCommand, HealthCommand, SnapshotCommand,
};
use crampet_driver_api::{
    ActAction, ActPayload, ActTarget, AlertAction, AlertPayload, AppPayload, AppState,
    ElementQuery, ElementType, EmptyPayload, RawNode, SnapshotPayload,
};
use crampet_driver_client::{DriverClient, HttpUIDriver};
use crampet_primitives::error::Code;
use crampet_primitives::{CrampetError, Permission, Platform, Role, permission};
use crampet_processes::{ProcessCommand, ProcessRunner, ProcessRunning};
use crampet_projects::config::{Container, IosTarget};
use crampet_projects::{
    AppTarget, Build, BuildStrategy, ProjectConfig, ProjectInspector, ProjectKind,
};

const APP_ID: &str = "dev.crampet.fixtures.sampleapp";

/// Whether the E2E suites run: they are also `#[ignore]`d, so a plain run never builds Xcode
/// projects.
fn enabled() -> bool {
    std::env::var("CRAMPET_E2E").as_deref() == Ok("1")
}

fn device_spec() -> DeviceSpec {
    std::env::var("CRAMPET_E2E_DEVICE_ID").map_or_else(
        |_| DeviceSpec::model("iPhone 17", None),
        |id| DeviceSpec::id(DeviceId::new(id)),
    )
}

fn repo() -> PathBuf {
    DriverSources::compiled_checkout()
}

/// `.build/e2e-rust`: the Swift suites' `.build/e2e` would share their driver cache and builds.
fn output() -> PathBuf {
    repo().join(".build/e2e-rust")
}

fn fixture() -> PathBuf {
    repo().join("fixtures/sample-ios-app")
}

/// Builds the target the fixture's `crampet.yaml` names, as `crampet build` would.
async fn fixture_build() -> Build {
    let yaml = std::fs::read_to_string(fixture().join(".crampet/crampet.yaml")).unwrap();
    let config = ProjectConfig::from_yaml_text(&yaml, None).unwrap();
    let target = config.targets.target(Platform::Ios).unwrap();
    XcodeBuildStrategy::new(output().join("builds"), ProcessRunner::default())
        .build(&target, &config.id, &fixture(), false)
        .await
        .unwrap()
}

/// The driver, built once per source change into `.build/e2e-rust/driver`.
async fn driver_build() -> DriverBuildProduct {
    DriverBuild::new(repo())
        .with_cache_root(output().join("driver"))
        .build(None)
        .await
        .unwrap()
}

fn driver_process(product: &DriverBuildProduct, device: &DeviceId, log: &str) -> DriverProcess {
    DriverProcess::new(&product.xctestrun, device.clone(), output().join(log))
}

/// Starts the driver, runs `body` with its client, and stops the driver however `body` ends.
async fn run_driver<T, F: Future<Output = Result<T, CrampetError>>>(
    driver: &DriverProcess,
    body: impl FnOnce(DriverClient) -> F,
) -> Result<T, CrampetError> {
    let Some(client) = driver.start().await? else {
        unreachable!("nothing else stops this driver");
    };
    let value = body(client).await;
    driver.stop().await;
    value
}

/// Polls `condition` every `every` until it holds or `within` passes; whether it held.
async fn wait_until<F: Future<Output = Result<bool, CrampetError>>>(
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

fn contains(node: &RawNode, predicate: &dyn Fn(&RawNode) -> bool) -> bool {
    predicate(node) || node.children.iter().any(|child| contains(child, predicate))
}

fn has_identifier(node: &RawNode, identifier: &str) -> bool {
    contains(node, &|node| node.identifier.as_deref() == Some(identifier))
}

fn element(query: ElementQuery) -> ActTarget {
    ActTarget::Element {
        query,
        expected_frame: None,
    }
}

async fn act(
    client: &DriverClient,
    action: ActAction,
    query: ElementQuery,
    timeout_ms: i64,
) -> Result<(), CrampetError> {
    let mut payload = ActPayload::new(APP_ID, element(query), action);
    payload.timeout_ms = timeout_ms;
    client.send(ActCommand, payload, None).await.map(|_| ())
}

async fn tap(client: &DriverClient, query: ElementQuery) -> Result<(), CrampetError> {
    act(client, ActAction::Tap {}, query, 5000).await
}

fn alert(action: AlertAction, app: bool, timeout_ms: i64) -> AlertPayload {
    let mut payload = AlertPayload::new(action);
    payload.app_id = app.then(|| APP_ID.to_owned());
    payload.timeout_ms = timeout_ms;
    payload
}

/// Polls snapshots until an element with `identifier` shows up (one look when `timeout_ms` is
/// 0).
async fn wait_for(
    client: &DriverClient,
    identifier: &str,
    timeout_ms: u64,
) -> Result<(), CrampetError> {
    let shown = wait_until(
        Duration::from_millis(timeout_ms),
        Duration::from_millis(200),
        || async {
            let raw = client
                .send(SnapshotCommand, SnapshotPayload::new(APP_ID), None)
                .await?;
            Ok(has_identifier(&raw.app, identifier))
        },
    )
    .await?;
    if shown {
        Ok(())
    } else {
        Err(CrampetError::new(
            Code::TargetNotFound,
            format!("{identifier} didn't show up"),
        ))
    }
}

/// Polls until no alert-style prompt shows, in the app or the system.
async fn wait_for_no_alert(client: &DriverClient) -> Result<(), CrampetError> {
    let gone = wait_until(
        Duration::from_secs(3),
        Duration::from_millis(200),
        || async {
            let shown = client
                .send(AlertCommand, alert(AlertAction::Get {}, true, 0), None)
                .await?;
            Ok(shown.alert.is_none())
        },
    )
    .await?;
    if gone {
        Ok(())
    } else {
        Err(CrampetError::new(
            Code::Internal,
            "The alert is still showing",
        ))
    }
}

/// `simctl launch` returns before `XCTest` sees the app in the foreground.
async fn wait_for_foreground(client: &DriverClient) -> Result<(), CrampetError> {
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
    if foreground {
        Ok(())
    } else {
        Err(CrampetError::new(
            Code::AppNotRunning,
            format!("{APP_ID} isn't in the foreground"),
        ))
    }
}

fn arguments(arguments: &[&str]) -> Vec<String> {
    arguments
        .iter()
        .map(|&argument| argument.to_owned())
        .collect()
}

#[tokio::test(flavor = "multi_thread")]
#[ignore = "needs a simulator: CRAMPET_E2E=1"]
async fn driver_serves_the_fixture_app() {
    if !enabled() {
        return;
    }
    let lifecycle = SimctlLifecycle::new(ProcessRunner::default());

    let start = Instant::now();
    let device = lifecycle.boot(&device_spec()).await.unwrap().id;
    println!("▸ Booted {device} in {:?}", start.elapsed());

    let start = Instant::now();
    let product = driver_build().await;
    println!(
        "▸ Driver build ({}, key {}) in {:?}",
        if product.was_cached { "cached" } else { "cold" },
        product.cache_key,
        start.elapsed()
    );

    let start = Instant::now();
    let app = fixture_build().await.artifact;
    lifecycle.install(&app, &device).await.unwrap();
    lifecycle
        .launch(
            APP_ID,
            &device,
            &arguments(&["-crampetSkipLogin"]),
            &HashMap::new(),
        )
        .await
        .unwrap();
    println!(
        "▸ Fixture app installed and launched in {:?}",
        start.elapsed()
    );

    let start = Instant::now();
    let driver = driver_process(&product, &device, "driver.log");
    let client = driver.start().await.unwrap().unwrap();
    println!(
        "▸ Driver cold start (launch → healthy) in {:?}",
        start.elapsed()
    );
    assert_eq!(driver.state(), DriverProcessState::Ready);

    let checked = async {
        let health = client.send(HealthCommand, EmptyPayload {}, None).await?;
        assert_eq!(health.protocol_version, commands::VERSION);
        assert_eq!(health.platform, Platform::Ios);
        for command in ["/v1/health", "/v1/snapshot", "/v1/act"] {
            assert!(
                health.supported_commands.iter().any(|c| c == command),
                "{command}"
            );
        }
        assert_eq!(
            driver.health().map(|health| health.supported_commands),
            Some(health.supported_commands)
        );
        // The app may still be drawing its first screen.
        let found = wait_until(
            Duration::from_secs(15),
            Duration::from_millis(250),
            || async {
                let raw = client
                    .send(SnapshotCommand, SnapshotPayload::new(APP_ID), None)
                    .await?;
                Ok(has_identifier(&raw.app, "home.greeting"))
            },
        )
        .await?;
        assert!(found, "home.greeting in the snapshot");
        Ok::<_, CrampetError>(())
    }
    .await;
    if let Err(error) = checked {
        driver.stop().await;
        panic!("{error}");
    }

    let start = Instant::now();
    driver.stop().await;
    println!("▸ Driver stopped in {:?}", start.elapsed());
    assert_eq!(driver.state(), DriverProcessState::Stopped);
}

/// Settings, permissions, video, app logs and crash reports on a real simulator. The fixture's
/// `bug-crash-settings` variant crashes (Swift `fatalError`) when Settings › About opens.
#[tokio::test(flavor = "multi_thread")]
#[ignore = "needs a simulator: CRAMPET_E2E=1"]
#[allow(clippy::too_many_lines)] // One step after another, as the Swift test.
async fn simctl_collects_evidence() {
    if !enabled() {
        return;
    }
    let runner = ProcessRunner::default();
    let lifecycle = SimctlLifecycle::new(runner.clone());
    let device = lifecycle.boot(&device_spec()).await.unwrap().id;
    let product = driver_build().await;
    let _ = lifecycle.uninstall(APP_ID, &device).await;
    lifecycle
        .install(&fixture_build().await.artifact, &device)
        .await
        .unwrap();

    lifecycle
        .prepare(&device, &DeviceSettings::standard())
        .await
        .unwrap();
    let simctl = |words: &[&str]| {
        let mut all = vec!["simctl"];
        all.extend_from_slice(words);
        ProcessCommand::new("/usr/bin/xcrun", all)
    };
    let status_bar = runner
        .run(
            &simctl(&["status_bar", device.as_str(), "list"]),
            None,
            true,
        )
        .await
        .unwrap();
    assert!(status_bar.stdout_text().contains("Time: 9:41"));
    let appearance = runner
        .run(&simctl(&["ui", device.as_str(), "appearance"]), None, true)
        .await
        .unwrap();
    assert_eq!(appearance.stdout_text().trim(), "light");
    lifecycle
        .set_permission(
            Permission::Photos,
            permission::State::Granted,
            APP_ID,
            &device,
        )
        .await
        .unwrap();
    lifecycle
        .set_permission(
            Permission::Photos,
            permission::State::NotDetermined,
            APP_ID,
            &device,
        )
        .await
        .unwrap();

    let since = SystemTime::now();
    let video = output().join("crash.mp4");
    std::fs::create_dir_all(output()).unwrap();
    let start = Instant::now();
    let recording = lifecycle.start_video(&device, &video).await.unwrap();
    println!("▸ Video recording started in {:?}", start.elapsed());

    let crashed_at = match crash_in_about(&lifecycle, &device, &product).await {
        Ok(at) => at,
        Err(error) => {
            let _ = recording.stop().await;
            panic!("{error}");
        }
    };

    let start = Instant::now();
    recording.stop().await.unwrap();
    let size = std::fs::metadata(&video).map_or(0, |metadata| metadata.len());
    println!(
        "▸ Video stopped in {:?}: {} KB",
        start.elapsed(),
        size / 1024
    );
    assert!(size > 0);

    let start = Instant::now();
    let logs = lifecycle.app_logs(APP_ID, &device, since).await.unwrap();
    println!(
        "▸ {} log lines ({} from the app) in {:?}",
        logs.len(),
        logs.iter().filter(|line| !line.is_system).count(),
        start.elapsed()
    );
    assert!(
        logs.iter()
            .any(|line| !line.is_system && line.message == "Launched variant=bug-crash-settings")
    );

    // The report shows up a few seconds after the crash.
    let mut found = None;
    while found.is_none() && crashed_at.elapsed() < Duration::from_secs(60) {
        found = lifecycle
            .crash_reports(APP_ID, &device, since)
            .await
            .unwrap()
            .into_iter()
            .next();
        if found.is_none() {
            tokio::time::sleep(Duration::from_millis(500)).await;
        }
    }
    println!(
        "▸ Crash report after {:?}: {}",
        crashed_at.elapsed(),
        found
            .as_ref()
            .and_then(|report| report.reason.as_deref())
            .unwrap_or("none")
    );
    let report = found.expect("a crash report");
    // On simulators the report carries the signal only; Swift's message is in the app's log.
    assert_eq!(report.reason.as_deref(), Some("Trace/BPT trap: 5"));
    let fatal_error = lifecycle
        .app_logs(APP_ID, &device, since)
        .await
        .unwrap()
        .into_iter()
        .find(|line| line.message.contains("Fatal error: bug-crash-settings"));
    assert_eq!(fatal_error.map(|line| line.is_system), Some(false));
    assert!(report.exception.is_some());
    assert_ne!(report.frames, Vec::<String>::new());
    println!(
        "  {} · {}",
        report.exception.as_deref().unwrap_or("?"),
        report
            .frames
            .iter()
            .take(3)
            .cloned()
            .collect::<Vec<_>>()
            .join(" · ")
    );
}

/// Launches the crash variant and taps Settings › About (`UIKit`), which crashes the app. Returns
/// when the crash happened.
async fn crash_in_about(
    lifecycle: &SimctlLifecycle,
    device: &DeviceId,
    product: &DriverBuildProduct,
) -> Result<Instant, CrampetError> {
    lifecycle
        .launch(
            APP_ID,
            device,
            &arguments(&[
                "-crampetSkipLogin",
                "-crampetDisableAnimations",
                "-crampetVariant",
                "bug-crash-settings",
            ]),
            &HashMap::new(),
        )
        .await?;
    let driver = driver_process(product, device, "driver-evidence.log");
    run_driver(&driver, |client| async move {
        let tapped = async {
            let button = |label: &str| ElementQuery::by_label(label).of_type(ElementType::BUTTON);
            act(&client, ActAction::Tap {}, button("Settings"), 10_000).await?;
            act(&client, ActAction::Tap {}, button("About (UIKit)"), 10_000).await
        }
        .await;
        match tapped {
            // The second tap can race the crash.
            Ok(()) => Ok(Instant::now()),
            Err(error) if error.code == Code::AppNotRunning => Ok(Instant::now()),
            Err(error) => Err(error),
        }
    })
    .await
}

/// The fixture's in-app alert ("Delete card?") through the driver's `alert` command: read it,
/// cancel it, then confirm it and see the card go. Also records where a `SwiftUI` alert lands in a
/// snapshot: in the app's own tree, not on a system surface.
#[tokio::test(flavor = "multi_thread")]
#[ignore = "needs a simulator: CRAMPET_E2E=1"]
async fn driver_handles_the_in_app_alert() {
    if !enabled() {
        return;
    }
    let lifecycle = SimctlLifecycle::new(ProcessRunner::default());
    let device = lifecycle.boot(&device_spec()).await.unwrap().id;
    let product = driver_build().await;
    lifecycle
        .install(&fixture_build().await.artifact, &device)
        .await
        .unwrap();
    lifecycle
        .launch(
            APP_ID,
            &device,
            &arguments(&["-crampetSkipLogin", "-crampetDisableAnimations"]),
            &HashMap::new(),
        )
        .await
        .unwrap();
    let driver = driver_process(&product, &device, "driver-alert.log");
    run_driver(&driver, check_in_app_alert).await.unwrap();
}

async fn check_in_app_alert(client: DriverClient) -> Result<(), CrampetError> {
    let client = &client;
    wait_for_foreground(client).await?;
    let card = ElementQuery::by_label("Single-use card").of_type(ElementType::BUTTON);
    tap(
        client,
        ElementQuery::by_label("Pay").of_type(ElementType::BUTTON),
    )
    .await?;
    act(client, ActAction::ScrollIntoView {}, card.clone(), 5000).await?;
    tap(client, card).await?;
    // First visit per launch.
    tap(
        client,
        ElementQuery::by_label("Got it").of_type(ElementType::BUTTON),
    )
    .await?;
    tap(client, ElementQuery::by_identifier("suc.generate")).await?;
    wait_for(client, "suc.cardNumber", 8000).await?;

    tap(client, ElementQuery::by_identifier("suc.delete")).await?;
    let shown = client
        .send(AlertCommand, alert(AlertAction::Get {}, true, 3000), None)
        .await?;
    let shown = shown.alert.expect("the in-app alert");
    println!("▸ In-app alert: {shown:?}");
    assert_eq!(shown.title.as_deref(), Some("Delete card?"));
    assert_eq!(
        shown.message.as_deref(),
        Some("The card number stops working right away.")
    );
    // Each SwiftUI alert button is nested in another with the same label: listed once.
    let mut buttons = shown.buttons.clone();
    buttons.sort();
    assert_eq!(buttons, ["Cancel", "Delete"]);
    // Without the app's id, only system (SpringBoard) alerts count.
    let system_only = client
        .send(AlertCommand, alert(AlertAction::Get {}, false, 0), None)
        .await?;
    assert_eq!(system_only.alert, None);

    // Where agents see it: the alert is part of the app's tree, not a system surface, so an
    // agent can tap its buttons by ref like any other element.
    let session = DeviceSession::new(
        APP_ID,
        Arc::new(HttpUIDriver::new(client.clone(), IosRules)),
    );
    let snapshot = session.observe().await?;
    println!(
        "▸ Agent view with the alert open:\n{}",
        snapshot.agent_view(false)
    );
    assert_eq!(snapshot.system.len(), 0);
    let alert_node: &ElementNode = snapshot
        .root
        .pre_order()
        .into_iter()
        .find(|node| node.role == Role::Alert)
        .expect("an alert node");
    assert_eq!(alert_node.label.as_deref(), Some("Delete card?"));
    let cancel = alert_node
        .pre_order()
        .into_iter()
        .find(|node| node.role == Role::Button && node.label.as_deref() == Some("Cancel"))
        .expect("its Cancel button");
    assert_eq!(cancel.identifier.as_deref(), Some("suc.deleteCancel"));
    println!(
        "▸ Cancel is {}, found again by {:?}",
        cancel.r#ref,
        snapshot.query(cancel)
    );
    let tapped = session.tap(&cancel.r#ref).await?;
    assert!(tapped.changed);
    wait_for_no_alert(client).await?;
    wait_for(client, "suc.cardNumber", 0).await?;

    // Cancel through the alert command: the card stays.
    tap(client, ElementQuery::by_identifier("suc.delete")).await?;
    let mut dismiss = alert(AlertAction::Dismiss {}, true, 0);
    dismiss.timeout_ms = AlertPayload::new(AlertAction::Dismiss {}).timeout_ms;
    let dismissed = client.send(AlertCommand, dismiss, None).await?;
    assert_eq!(
        dismissed.alert.and_then(|alert| alert.title).as_deref(),
        Some("Delete card?")
    );
    wait_for_no_alert(client).await?;
    wait_for(client, "suc.cardNumber", 0).await?;

    // Confirm through the alert command: the card is deleted.
    tap(client, ElementQuery::by_identifier("suc.delete")).await?;
    let delete = AlertAction::TapButton {
        label: "Delete".into(),
    };
    client
        .send(AlertCommand, alert(delete, true, 3000), None)
        .await?;
    wait_for_no_alert(client).await?;
    wait_for(client, "suc.deleted", 8000).await?;
    let after = client
        .send(SnapshotCommand, SnapshotPayload::new(APP_ID), None)
        .await?;
    assert!(!has_identifier(&after.app, "suc.cardNumber"));
    Ok(())
}

/// Builds the fixture app with the real `xcodebuild` (no simulator needed).
#[tokio::test(flavor = "multi_thread")]
#[ignore = "needs Xcode: CRAMPET_E2E=1"]
async fn building_twice_leaves_xcode_nothing_to_do() {
    if !enabled() {
        return;
    }
    let first = fixture_build().await;
    assert_eq!(
        first.artifact.file_name().and_then(|name| name.to_str()),
        Some("SampleApp.app")
    );

    let start = Instant::now();
    let second = fixture_build().await;
    let elapsed = start.elapsed();
    assert_eq!(second.fingerprint, first.fingerprint, "the same app");
    assert_ne!(second.artifact, first.artifact, "a copy for each build");
    assert_eq!(
        second.artifact.file_name().and_then(|name| name.to_str()),
        Some("SampleApp.app")
    );
    assert!(first.artifact.exists());
    assert!(
        elapsed < Duration::from_secs(15),
        "an up-to-date build took {elapsed:?}"
    );
}

#[tokio::test(flavor = "multi_thread")]
#[ignore = "needs Xcode: CRAMPET_E2E=1"]
async fn inspects_the_fixture_app() {
    if !enabled() {
        return;
    }
    let descriptor = ProjectInspector::new(XcodebuildProjectReader::default())
        .inspect(&fixture())
        .await
        .unwrap();

    assert_eq!(descriptor.kind, ProjectKind::IosNative);
    assert_eq!(
        descriptor.targets,
        [AppTarget::Ios(IosTarget::new(
            Container::Project("SampleApp.xcodeproj".into()),
            "SampleApp",
            APP_ID,
        ))]
    );
    descriptor.check_supported().unwrap();
}
