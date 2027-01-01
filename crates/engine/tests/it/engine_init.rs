//! `crampet init`'s use case: the inspected app, a new id and a pinned
//! device (D49), written so that opening the project reads them back.

use crate::support;

use std::collections::BTreeMap;
use std::fs;
use std::path::PathBuf;
use std::sync::Arc;

use crampet_device::DeviceInfo;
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
async fn init_writes_the_app_a_new_id_and_the_newest_iphone() {
    // Given an app's folder
    let root = app_folder();
    let engine = engine();

    // When the project is initialised
    let project = engine.init_project(&root, None, None, None).await.unwrap();

    // Then it pins the app and the newest iPhone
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
async fn the_pinned_device_is_the_newest_match() {
    // Given the simulators without the one on the newest runtime, or a model asked for
    for (name, without, model) in [
        (
            "the latest generation's base model wins on one runtime",
            Some("iPhone Air"),
            None,
        ),
        (
            "a model is pinned on its newest runtime",
            None,
            Some("iPhone 18"),
        ),
    ] {
        let simulators = simulators()
            .into_iter()
            .filter(|s| Some(s.name.as_str()) != without)
            .collect();
        let engine = engine_with(simulators, &[("App", vec![app()])]);

        // When the project is initialised
        let project = engine
            .init_project(&app_folder(), None, None, model)
            .await
            .unwrap();

        // Then the iPhone 18 is pinned
        assert_eq!(
            project.config.device.ios,
            Some(pinned("iPhone 18", "27")),
            "{name}"
        );
    }
}

#[tokio::test]
async fn the_scheme_chooses_the_app() {
    // Given two schemes
    let engine = engine_with(
        simulators(),
        &[("App", vec![app()]), ("App Staging", vec![staging()])],
    );

    // When the staging scheme is chosen
    let project = engine
        .init_project(&app_folder(), Some("App Staging"), None, None)
        .await
        .unwrap();

    // Then its app is written
    let ios = project.config.targets.ios.unwrap();
    assert_eq!(ios.bundle_id, "com.example.app.staging");
    assert_eq!(ios.configuration, "Staging");
}

#[tokio::test]
async fn a_chosen_target_is_written_without_inspecting_again() {
    // Given no Xcode project: inspecting would fail with PROJECT_UNSUPPORTED
    let root = support::folder();

    // When the project is initialised with that target
    let project = engine()
        .init_project_for(&root, target(), None)
        .await
        .unwrap();

    // Then it is written with a pinned device
    assert_eq!(
        project.config.targets.ios.clone().map(AppTarget::Ios),
        Some(target())
    );
    assert_eq!(project.config.device.ios, Some(pinned("iPhone Air", "27")));
}

#[tokio::test]
async fn an_existing_project_is_refused_before_inspecting() {
    // Given a Crampet project with no Xcode project to inspect
    let root = support::project(None, &BTreeMap::new());

    // When it is initialised again
    let error = engine()
        .init_project(&root, None, None, None)
        .await
        .unwrap_err();

    // Then it is refused as already a project
    assert_eq!(error.code, Code::InvalidArguments);
    assert!(error.message.ends_with("is already a Crampet project"));
}

#[tokio::test]
async fn without_a_simulator_to_pin_it_is_refused_and_nothing_is_written() {
    let unavailable = DeviceInfo {
        is_available: false,
        ..simulator("iPhone 17", "26.0")
    };
    // Given a model no simulator has, or no simulator that is available
    for (simulators, model, message, hint) in [
        (
            simulators(),
            Some("iPhone 99"),
            "No available simulator is a `iPhone 99`",
            "Available: iPad Pro 13-inch (M5) (iOS 27.1), iPhone 17",
        ),
        (
            vec![unavailable],
            None,
            "No iPhone simulator is available",
            "Install an iOS runtime in Xcode › Settings › Components, or with \
             `xcodebuild -downloadPlatform iOS`.",
        ),
    ] {
        let root = app_folder();
        let engine = engine_with(simulators, &[("App", vec![app()])]);

        // When the project is initialised
        let error = engine
            .init_project(&root, None, None, model)
            .await
            .unwrap_err();

        // Then the device isn't found and no folder is made
        assert_eq!(error.code, Code::DeviceNotFound, "{message}");
        assert_eq!(error.message, message);
        let found = error.hint.unwrap_or_default();
        assert!(found.starts_with(hint), "{found}");
        assert!(!root.join(".crampet").exists(), "{message}");
    }
}
