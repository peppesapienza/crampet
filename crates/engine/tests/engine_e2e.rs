//! `EngineE2ETests.swift`: `crampet init`, `inspect` and `build` on a copy of the fixture, with
//! the real `xcodebuild` and `simctl` (no simulator boots).
//!
//!     CRAMPET_E2E=1 cargo nextest run -p crampet-engine --test engine_e2e --run-ignored all
#![cfg(target_os = "macos")]

mod support;

use std::path::Path;
use std::process::Command;

use crampet_primitives::Platform;
use crampet_projects::AppTarget;
use crampet_projects::config::{Container, IosTarget};

#[tokio::test(flavor = "multi_thread")]
#[ignore = "needs Xcode: CRAMPET_E2E=1"]
async fn init_inspect_and_build_a_copy_of_the_fixture() {
    if std::env::var("CRAMPET_E2E").as_deref() != Ok("1") {
        return;
    }
    let root = support::folder();
    let fixture = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../fixtures/sample-ios-app");
    for item in ["SampleApp", "SampleApp.xcodeproj"] {
        let copied = Command::new("cp")
            .arg("-R")
            .arg(fixture.join(item))
            .arg(root.join(item))
            .status()
            .unwrap();
        assert!(copied.success(), "copying {item}");
    }
    let engine = support::engine(&[]);

    let descriptor = engine.inspect(&root).await.unwrap();
    let project = engine.init_project(&root, None, None, None).await.unwrap();

    assert_eq!(
        descriptor.target(None, None).unwrap(),
        AppTarget::Ios(IosTarget::new(
            Container::Project("SampleApp.xcodeproj".to_owned()),
            "SampleApp",
            "dev.crampet.fixtures.sampleapp"
        ))
    );
    assert_eq!(
        project
            .config
            .targets
            .ios
            .clone()
            .map(AppTarget::Ios)
            .as_ref(),
        descriptor.targets.first()
    );
    assert!(
        project
            .config
            .device
            .ios
            .as_ref()
            .is_some_and(|ios| ios.model.starts_with("iPhone"))
    );
    assert_eq!(engine.open_project(&root).await.unwrap(), project);

    let build = engine.build(&project, Platform::Ios, false).await.unwrap();
    let again = engine.build(&project, Platform::Ios, false).await.unwrap();

    assert_eq!(
        build.artifact.file_name().and_then(|name| name.to_str()),
        Some("SampleApp.app")
    );
    assert!(build.artifact.exists());
    assert_eq!(build.fingerprint.len(), 16);
    assert_eq!(again.fingerprint, build.fingerprint);
}
