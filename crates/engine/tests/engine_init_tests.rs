//! `crampet init`'s use case: the inspected app, a new id and a pinned
//! device (D49), written so that opening the project reads them back.

mod support;

use std::collections::BTreeMap;
use std::fs;
use std::path::PathBuf;
use std::sync::Arc;

use crampet_device::{DeviceId, DeviceInfo, DeviceState, OsVersion};
use crampet_engine::Engine;
use crampet_primitives::error::Code;
use crampet_projects::config::{Container, IosDevice, IosTarget, Services};
use crampet_projects::{AppTarget, XcodeApp};
use support::{FakeBuildStrategy, fake_adapters, simulator};

fn app() -> XcodeApp {
    XcodeApp {
        target: "App".to_owned(),
        bundle_id: "com.example.app".to_owned(),
        configuration: "Debug".to_owned(),
    }
}

fn staging() -> XcodeApp {
    XcodeApp {
        target: "App".to_owned(),
        bundle_id: "com.example.app.staging".to_owned(),
        configuration: "Staging".to_owned(),
    }
}

fn target() -> AppTarget {
    AppTarget::Ios(IosTarget::new(
        Container::Project("App.xcodeproj".to_owned()),
        "App",
        "com.example.app",
    ))
}

fn simulators() -> Vec<DeviceInfo> {
    vec![
        simulator("iPhone 17", "27.0"),
        simulator("iPhone 18 Pro Max", "27.0"),
        simulator("iPhone 18 Pro", "27.0"),
        simulator("iPhone 18", "27.0"),
        simulator("iPhone 18", "26.4"),
        simulator("iPhone Air", "27.1"),
        simulator("iPad Pro 13-inch (M5)", "27.1"),
    ]
}

fn app_folder() -> PathBuf {
    let root = support::folder();
    fs::create_dir_all(root.join("App.xcodeproj")).unwrap();
    root
}

fn engine_with(simulators: Vec<DeviceInfo>, apps: &[(&str, Vec<XcodeApp>)]) -> Engine {
    let apps = apps
        .iter()
        .map(|(scheme, apps)| ((*scheme).to_owned(), apps.clone()))
        .collect::<BTreeMap<_, _>>();
    support::engine_with(fake_adapters(
        simulators,
        apps,
        Arc::new(FakeBuildStrategy::default()),
    ))
}

fn engine() -> Engine {
    engine_with(simulators(), &[("App", vec![app()])])
}

fn pinned(model: &str, os: &str) -> IosDevice {
    IosDevice {
        model: model.to_owned(),
        os: Some(os.to_owned()),
        services: Services::default(),
    }
}

#[tokio::test]
async fn writes_the_app_a_new_id_and_the_newest_iphone() {
    let root = app_folder();
    let engine = engine();

    let project = engine.init_project(&root, None, None, None).await.unwrap();

    assert!(uuid::Uuid::try_parse(project.id().as_str()).is_ok());
    assert_eq!(
        project.config.targets.ios.clone().map(AppTarget::Ios),
        Some(target())
    );
    // The newest runtime an iPhone has, then the latest generation's shortest name.
    assert_eq!(project.config.device.ios, Some(pinned("iPhone Air", "27")));
    assert_eq!(engine.open_project(&root).await.unwrap(), project);
    assert_eq!(
        fs::read_to_string(root.join(".crampet/.gitignore")).unwrap(),
        "local/\nenv/*.env\n"
    );
}

#[tokio::test]
async fn the_latest_generations_base_model_wins_on_one_runtime() {
    let engine = engine_with(
        simulators()
            .into_iter()
            .filter(|s| s.name != "iPhone Air")
            .collect(),
        &[("App", vec![app()])],
    );

    let project = engine
        .init_project(&app_folder(), None, None, None)
        .await
        .unwrap();

    assert_eq!(project.config.device.ios, Some(pinned("iPhone 18", "27")));
}

#[tokio::test]
async fn a_model_is_pinned_on_its_newest_runtime() {
    let project = engine()
        .init_project(&app_folder(), None, None, Some("iPhone 18"))
        .await
        .unwrap();

    assert_eq!(project.config.device.ios, Some(pinned("iPhone 18", "27")));
}

#[tokio::test]
async fn the_scheme_chooses_the_app() {
    let engine = engine_with(
        simulators(),
        &[("App", vec![app()]), ("App Staging", vec![staging()])],
    );

    let project = engine
        .init_project(&app_folder(), Some("App Staging"), None, None)
        .await
        .unwrap();

    let ios = project.config.targets.ios.unwrap();
    assert_eq!(ios.bundle_id, "com.example.app.staging");
    assert_eq!(ios.configuration, "Staging");
}

#[tokio::test]
async fn a_chosen_target_is_written_without_inspecting_again() {
    // No Xcode project: inspecting would fail with PROJECT_UNSUPPORTED.
    let root = support::folder();

    let project = engine()
        .init_project_for(&root, target(), None)
        .await
        .unwrap();

    assert_eq!(
        project.config.targets.ios.clone().map(AppTarget::Ios),
        Some(target())
    );
    assert_eq!(project.config.device.ios, Some(pinned("iPhone Air", "27")));
}

#[tokio::test]
async fn an_existing_project_is_refused_before_inspecting() {
    // No Xcode project: inspecting would fail with PROJECT_UNSUPPORTED instead.
    let root = support::project(None, &BTreeMap::new());

    let error = engine()
        .init_project(&root, None, None, None)
        .await
        .unwrap_err();

    assert_eq!(error.code, Code::InvalidArguments);
    assert!(error.message.ends_with("is already a Crampet project"));
}

#[tokio::test]
async fn a_model_no_simulator_has_is_refused_and_nothing_is_written() {
    let root = app_folder();

    let error = engine()
        .init_project(&root, None, None, Some("iPhone 99"))
        .await
        .unwrap_err();

    assert_eq!(error.code, Code::DeviceNotFound);
    assert_eq!(error.message, "No available simulator is a `iPhone 99`");
    assert!(
        error.hint.as_deref().is_some_and(
            |hint| hint.starts_with("Available: iPad Pro 13-inch (M5) (iOS 27.1), iPhone 17")
        ),
        "{:?}",
        error.hint
    );
    assert!(!root.join(".crampet").exists());
}

#[tokio::test]
async fn no_simulator_is_refused() {
    let unavailable = DeviceInfo {
        id: DeviceId::new("old"),
        name: "iPhone 17".to_owned(),
        model: "iPhone 17".to_owned(),
        os_name: "iOS".to_owned(),
        os_version: OsVersion::new(vec![26]),
        state: DeviceState::Shutdown,
        is_available: false,
    };

    let error = engine_with(vec![unavailable], &[("App", vec![app()])])
        .init_project(&app_folder(), None, None, None)
        .await
        .unwrap_err();

    assert_eq!(error.code, Code::DeviceNotFound);
    assert_eq!(error.message, "No iPhone simulator is available");
    assert_eq!(
        error.hint.as_deref(),
        Some(
            "Install an iOS runtime in Xcode › Settings › Components, or with \
             `xcodebuild -downloadPlatform iOS`."
        )
    );
}
