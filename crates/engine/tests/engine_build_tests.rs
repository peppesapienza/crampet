//! `EngineBuildTests.swift`: `build` hands the config's target and the checkout to the build
//! strategy (D47).

mod support;

use std::collections::BTreeMap;
use std::fs;
use std::sync::Arc;

use crampet_engine::Engine;
use crampet_primitives::Platform;
use crampet_primitives::error::Code;
use crampet_projects::AppTarget;
use support::{BuildCall, FakeBuildStrategy, fake_adapters};

fn engine(builds: &Arc<FakeBuildStrategy>) -> Engine {
    support::engine_with(fake_adapters(vec![], BTreeMap::new(), Arc::clone(builds)))
}

#[tokio::test]
async fn builds_the_configs_target_in_the_checkout() {
    let builds = Arc::new(FakeBuildStrategy::default());
    let engine = engine(&builds);
    let project = engine
        .open_project(&support::project(None, &BTreeMap::new()))
        .await
        .unwrap();

    let build = engine.build(&project, Platform::Ios, true).await.unwrap();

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
    let builds = Arc::new(FakeBuildStrategy::default());
    let engine = engine(&builds);
    let project = engine
        .open_project(&support::project(None, &BTreeMap::new()))
        .await
        .unwrap();

    let error = engine
        .build(&project, Platform::Android, false)
        .await
        .unwrap_err();

    assert_eq!(error.code, Code::Unsupported);
    assert_eq!(error.message, "crampet.yaml has no android target");
    assert_eq!(builds.received(), []);
}

#[tokio::test]
async fn a_checkout_that_moved_is_refused() {
    let engine = engine(&Arc::new(FakeBuildStrategy::default()));
    let root = support::project(None, &BTreeMap::new());
    let project = engine.open_project(&root).await.unwrap();
    fs::remove_dir_all(root.join(".crampet")).unwrap();

    let error = engine
        .build(&project, Platform::Ios, false)
        .await
        .unwrap_err();

    assert_eq!(error.code, Code::InvalidArguments);
}
