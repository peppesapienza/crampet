//! `Engine::open_device`, a device prepared as a run does, and the device tools called by name on
//! a fake platform.

use crate::support;

use std::collections::HashSet;
use std::sync::Arc;

use crampet_device_test_support::{Element, ScriptedDriver, ui_driver};
use crampet_engine::{DeviceRequest, Engine};

use crampet_primitives::error::Code;
use crampet_primitives::{CrampetError, Role};
use crampet_projects::Project;
use support::runs::{Foreground, flows, screens};
use support::{FakePlatform, assert_nothing_left_running, configuration, sim_1};

fn request() -> DeviceRequest {
    DeviceRequest {
        device: Some(sim_1()),
        ..DeviceRequest::default()
    }
}

#[tokio::test]
async fn opening_prepares_the_device_and_refs_hold_from_one_call_to_the_next() {
    // Given a two-screen app
    let scripted = Arc::new(ScriptedDriver::new(screens()));
    let (engine, platform, project) = set_up(&scripted, None, &[]).await;

    // When the device is opened and an observed ref is tapped
    let request = DeviceRequest {
        launch_arguments: vec!["-skipLogin".to_owned()],
        ..request()
    };
    let bench = engine.open_device(&project, request).await.unwrap();
    let opened = platform.log();
    let home = bench.call("observe", "").await.unwrap();
    let tapped = bench.call("tap", r#"{"ref":"e3"}"#).await.unwrap();
    bench.stop().await;

    // Then it was prepared as for a run
    assert_eq!(bench.device.name, "iPhone 17");
    assert_eq!(bench.app_id, "com.example.app");
    assert_eq!(
        opened.into_iter().collect::<HashSet<_>>(),
        HashSet::from([
            "buildDriver".to_owned(),
            "boot id sim-1 in en_US".to_owned(),
            "install App.app".to_owned(),
            "startDriver sim-1".to_owned()
        ])
    );
    let names: Vec<&str> = bench.tools.iter().map(|tool| tool.name.as_str()).collect();
    for name in ["observe", "relaunch", "fill_secret"] {
        assert!(names.contains(&name), "{name}");
    }

    // Then the tap found the ref from the call before
    assert!(!home.is_error && home.text.contains("home.next"));
    assert!(!tapped.is_error && tapped.text.starts_with("Tapped e3."));
    assert!(tapped.text.contains("next.title"));
    assert_eq!(scripted.actions().len(), 1);

    // Then stopping stops the driver
    assert_eq!(
        platform.log().last().map(String::as_str),
        Some("stopDriver")
    );
}

#[tokio::test]
async fn a_refused_tap_is_an_error_result_and_a_bad_call_fails() {
    // Given an open device
    let scripted = Arc::new(ScriptedDriver::new(screens()));
    let (engine, _, project) = set_up(&scripted, None, &[]).await;
    let bench = engine.open_device(&project, request()).await.unwrap();

    // When a ref nobody handed out is tapped
    let stale = bench.call("tap", r#"{"ref":"e99"}"#).await.unwrap();

    // Then the agent gets an error it can recover from
    assert!(stale.is_error);

    for (name, tool, input) in [
        ("an unknown tool", "no_such_tool", ""),
        ("input that isn't an object", "tap", "[1]"),
        ("input that isn't JSON", "tap", "{"),
    ] {
        // When / then the call fails
        assert!(bench.call(tool, input).await.is_err(), "{name}");
    }
    bench.stop().await;
}

#[tokio::test]
async fn fill_secret_types_the_value_and_never_shows_it() {
    // Given a field that echoes what was typed, and a secret
    let field = |label: &str| {
        vec![
            Element::new(Role::TextField, "TextField")
                .identifier("pin")
                .label(label),
        ]
    };
    let scripted = Arc::new(ScriptedDriver::new(vec![field("PIN"), field("482915")]));
    let (engine, _, project) = set_up(&scripted, None, &[("SECRET_PIN", "482915")]).await;
    let bench = engine.open_device(&project, request()).await.unwrap();
    bench.call("observe", "").await.unwrap();

    // When it's filled by name and the screen read again
    let filled = bench
        .call("fill_secret", r#"{"ref":"e2","name":"PIN"}"#)
        .await
        .unwrap();
    let echoed = bench.call("observe", "").await.unwrap();
    let missing = bench
        .call("fill_secret", r#"{"ref":"e2","name":"NOPE"}"#)
        .await
        .unwrap();

    // Then the driver typed the value and the agent only saw its name
    assert!(scripted.actions()[0].contains("482915"));
    assert!(!filled.is_error && filled.text.contains("${secrets.PIN}"));
    assert!(!filled.text.contains("482915"));
    assert!(!echoed.text.contains("482915") && echoed.text.contains("${secrets.PIN}"));

    // Then an unknown name is an error
    assert!(missing.is_error);
    bench.stop().await;
}

#[tokio::test]
async fn a_failed_build_leaves_nothing_running() {
    // Given a build that fails
    let failure = CrampetError::new(Code::BuildFailed, "no");
    let scripted = Arc::new(ScriptedDriver::new(screens()));
    let (engine, platform, project) = set_up(&scripted, Some(failure), &[]).await;

    // When the device is opened
    let opened = engine.open_device(&project, request()).await;

    // Then it fails and no driver is left
    assert!(opened.is_err());
    assert_nothing_left_running(&platform.log());
}

#[tokio::test]
async fn an_undeclared_environment_is_refused() {
    // Given a project without the environment
    let scripted = Arc::new(ScriptedDriver::new(screens()));
    let (engine, platform, project) = set_up(&scripted, None, &[]).await;

    // When the device is opened in it
    let request = DeviceRequest {
        environment: Some("nowhere".to_owned()),
        ..DeviceRequest::default()
    };
    let opened = engine.open_device(&project, request).await;

    // Then nothing was touched
    assert!(opened.is_err());
    assert_eq!(platform.log(), Vec::<String>::new());
}

async fn set_up(
    scripted: &Arc<ScriptedDriver>,
    build_failure: Option<CrampetError>,
    environment: &[(&str, &str)],
) -> (Engine, FakePlatform, Project) {
    let ui = ui_driver(&Arc::new(Foreground(Arc::clone(scripted))));
    let platform = FakePlatform::new(ui, build_failure, false, None);
    let engine = Engine::with_adapters(configuration(environment), platform.adapters());
    let root = support::project(None, &flows());
    let project = engine.open_project(&root).await.unwrap();
    (engine, platform, project)
}
