//! `crampet init`, `inspect` and `build` on a copy of the fixture, with
//! the real `xcodebuild` and `simctl` (no simulator boots).
//!
//!     CRAMPET_E2E=1 cargo nextest run -p crampet-engine --test e2e build:: --run-ignored all
use std::collections::BTreeMap;

use crampet_engine::{Engine, EngineConfiguration};
use crampet_primitives::Platform;
use crampet_projects::AppTarget;
use crampet_projects::config::{Container, IosTarget};

use crate::fixture;

#[tokio::test(flavor = "multi_thread")]
#[ignore = "needs Xcode: CRAMPET_E2E=1"]
async fn a_new_project_is_inspected_initialised_and_built() {
    if std::env::var("CRAMPET_E2E").as_deref() != Ok("1") {
        return;
    }
    // Given an Xcode project Crampet has never seen
    let root = fixture::copy(&["SampleApp", "SampleApp.xcodeproj"]);
    let engine = Engine::new(EngineConfiguration::new(fixture::folder(), BTreeMap::new()));

    // When it's inspected and initialised
    let descriptor = engine.inspect(&root).await.unwrap();
    let project = engine.init_project(&root, None, None, None).await.unwrap();

    // Then its config names the app's target and an iPhone, and it opens again as it is
    descriptor.check_supported().unwrap();
    let target = AppTarget::Ios(IosTarget::new(
        Container::Project("SampleApp.xcodeproj".to_owned()),
        "SampleApp",
        "dev.crampet.fixtures.sampleapp",
    ));
    assert_eq!(descriptor.targets, std::slice::from_ref(&target));
    assert_eq!(
        project.config.targets.ios.clone().map(AppTarget::Ios),
        Some(target)
    );
    let device = project.config.device.ios.as_ref().unwrap();
    assert!(device.model.starts_with("iPhone"), "{}", device.model);
    assert_eq!(engine.open_project(&root).await.unwrap(), project);

    // When it's built twice
    let build = engine.build(&project, Platform::Ios, false).await.unwrap();
    let again = engine.build(&project, Platform::Ios, false).await.unwrap();

    // Then it's the same app, each build with a copy of its own
    assert_eq!(again.fingerprint, build.fingerprint);
    assert_ne!(again.artifact, build.artifact);
    for artifact in [build.artifact, again.artifact] {
        assert!(artifact.ends_with("SampleApp.app") && artifact.exists());
    }
}
