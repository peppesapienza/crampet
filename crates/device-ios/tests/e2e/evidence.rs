//! What a run collects from a simulator: settings, video, the app's log and its crash report. The
//! fixture's `bug-crash-settings` variant crashes (Swift `fatalError`) when Settings › About opens.

use std::collections::HashMap;
use std::sync::Arc;
use std::time::{Duration, SystemTime};

use crampet_device::{DeviceId, DeviceLifecycle, DeviceSettings};
use crampet_device_ios::{IosRules, SimctlLifecycle};
use crampet_driver_client::HttpUiDriver;
use crampet_primitives::error::Code;
use crampet_primitives::{CrampetError, Permission, permission};
use crampet_processes::{ProcessCommand, ProcessRunner, ProcessRunning};

use crate::support::{
    APP_ID, button, device_spec, driver_build, driver_process, enabled, fixture_build, output,
    poll, run_driver, tap,
};

async fn simctl(arguments: &[&str]) -> String {
    let words = ["simctl"].iter().chain(arguments).copied();
    let command = ProcessCommand::new("/usr/bin/xcrun", words);
    let output = ProcessRunner::default().run(&command, None, true).await;
    output.unwrap().stdout_text().trim().to_owned()
}

/// Taps through to the crash. The second tap can race it.
async fn crash_in_about(device: &DeviceId) -> Result<(), CrampetError> {
    let product = driver_build().await;
    let driver = driver_process(&product, device, "driver-evidence.log");
    run_driver(&driver, |client| async move {
        let driver = Arc::new(HttpUiDriver::new(client, IosRules));
        tap(&driver, &button("Settings")).await?;
        match tap(&driver, &button("About (UIKit)")).await {
            Err(error) if error.code != Code::AppNotRunning => Err(error),
            _ => Ok(()),
        }
    })
    .await
}

#[tokio::test(flavor = "multi_thread")]
#[ignore = "needs a simulator: CRAMPET_E2E=1"]
async fn a_crash_leaves_a_video_a_log_and_a_report() {
    if !enabled() {
        return;
    }
    // Given a simulator set up for a run
    let lifecycle = SimctlLifecycle::new(ProcessRunner::default());
    let device = lifecycle.boot(&device_spec(), &()).await.unwrap().info.id;
    let udid = device.as_str();
    lifecycle
        .prepare(&device, &DeviceSettings::standard())
        .await
        .unwrap();
    assert!(
        simctl(&["status_bar", udid, "list"])
            .await
            .contains("Time: 9:41")
    );
    assert_eq!(simctl(&["ui", udid, "appearance"]).await, "light");

    // And the app on it, with a permission given and taken back
    let app = fixture_build().await.artifact;
    lifecycle.install(&app, &device).await.unwrap();
    for state in [permission::State::Granted, permission::State::NotDetermined] {
        lifecycle
            .set_permission(Permission::Photos, state, APP_ID, &device)
            .await
            .unwrap();
    }

    // When it crashes while it's recorded
    let since = SystemTime::now();
    std::fs::create_dir_all(output()).unwrap();
    let video = output().join("crash.mp4");
    let recording = lifecycle.start_video(&device, &video).await.unwrap();
    let arguments = [
        "-crampetSkipLogin",
        "-crampetDisableAnimations",
        "-crampetVariant",
        "bug-crash-settings",
    ];
    lifecycle
        .launch(
            APP_ID,
            &device,
            &arguments.map(str::to_owned),
            &HashMap::new(),
        )
        .await
        .unwrap();
    let crashed = crash_in_about(&device).await;
    recording.stop().await.unwrap();
    crashed.unwrap();

    // Then the video has something in it
    assert!(std::fs::metadata(&video).unwrap().len() > 0);

    // And the crash report, which takes a few seconds, has the signal and the frames
    let report = poll(Duration::from_secs(60), || async {
        let reports = lifecycle.crash_reports(APP_ID, &device, since).await?;
        Ok(reports.into_iter().next())
    })
    .await
    .unwrap()
    .expect("a crash report");
    assert_eq!(report.reason.as_deref(), Some("Trace/BPT trap: 5"));
    assert!(report.exception.is_some());
    assert_ne!(report.frames, [] as [std::string::String; 0]);

    // And the app's own log has what it printed, Swift's message included, which the report lacks
    let log = lifecycle.app_logs(APP_ID, &device, since).await.unwrap();
    for message in [
        "Launched variant=bug-crash-settings",
        "Fatal error: bug-crash-settings",
    ] {
        assert!(
            log.iter()
                .any(|line| !line.is_system && line.message.contains(message)),
            "{message}"
        );
    }
}
