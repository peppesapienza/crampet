//! `build` hands the config's target and the checkout to the build strategy (D47).

use crate::support;

use std::collections::BTreeMap;
use std::fs;
use std::sync::Arc;

use crampet_engine::Engine;
use crampet_primitives::Platform;
use crampet_primitives::error::Code;
use crampet_projects::{AppTarget, Project};
use support::{BuildCall, FakeBuildStrategy, fake_adapters};

async fn set_up() -> (Engine, Arc<FakeBuildStrategy>, Project) {
    let builds = Arc::new(FakeBuildStrategy::default());
    let adapters = fake_adapters(vec![], BTreeMap::new(), Arc::clone(&builds));
    let engine = support::engine_with(adapters);
    let root = support::project(None, &BTreeMap::new());
    let project = engine.open_project(&root).await.unwrap();
    (engine, builds, project)
}

#[tokio::test]
async fn a_build_is_of_the_configs_target_in_the_checkout() {
    // Given an iOS project
    let (engine, builds, project) = set_up().await;

    // When it's built, forced
    let build = engine.build(&project, Platform::Ios, true).await.unwrap();

    // Then the strategy got the target and the checkout
    assert_eq!(
        builds.received(),
        [BuildCall {
            target: AppTarget::Ios(project.config.targets.ios.clone().unwrap()),
            project: project.id().clone(),
            root: project.root.clone(),
            force: true,
        }]
    );
    assert_eq!(build.fingerprint, "0123456789abcdef");
}

#[tokio::test]
async fn a_platform_without_a_target_is_unsupported() {
    // Given a project with no Android target
    let (engine, builds, project) = set_up().await;

    // When it's built for Android
    let built = engine.build(&project, Platform::Android, false).await;

    // Then it's refused before any build
    let error = built.unwrap_err();
    assert_eq!(error.code, Code::Unsupported);
    assert_eq!(error.message, "crampet.yaml has no android target");
    assert_eq!(builds.received(), []);
}

#[tokio::test]
async fn a_checkout_that_moved_is_refused() {
    // Given an opened project whose `.crampet` is gone
    let (engine, _, project) = set_up().await;
    fs::remove_dir_all(project.root.join(".crampet")).unwrap();

    // When it's built
    let built = engine.build(&project, Platform::Ios, false).await;

    // Then it's an argument error
    assert_eq!(built.unwrap_err().code, Code::InvalidArguments);
}
