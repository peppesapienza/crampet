//! `Engine::open_device`, a device prepared as a run does, and
//! the device tools called by name on a fake platform.

mod support;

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
    let scripted = Arc::new(ScriptedDriver::new(screens()));
    let (engine, platform, project) = set_up(&scripted, None, &[]).await;

    let bench = engine
        .open_device(
            &project,
            DeviceRequest {
                device: Some(sim_1()),
                launch_arguments: vec!["-skipLogin".to_owned()],
                ..DeviceRequest::default()
            },
        )
        .await
        .unwrap();
    assert_eq!(bench.device.name, "iPhone 17");
    assert_eq!(bench.app_id, "com.example.app");
    // As in a run: the device boots while the builds run, and the driver starts while the app
    // installs.
    let log = platform.log();
    assert_eq!(
        log.iter().cloned().collect::<HashSet<_>>(),
        HashSet::from([
            "buildDriver".to_owned(),
            "boot id sim-1 in en_US".to_owned(),
            "install App.app".to_owned(),
            "startDriver sim-1".to_owned()
        ])
    );
    let names: Vec<&str> = bench.tools.iter().map(|tool| tool.name.as_str()).collect();
    assert!(
        names.contains(&"observe") && names.contains(&"relaunch") && names.contains(&"fill_secret")
    );

    let home = bench.call("observe", "").await.unwrap();
    assert!(!home.is_error && home.text.contains("home.next"));
    // The ref comes from the call above; the next call uses it.
    let tapped = bench.call("tap", r#"{"ref":"e3"}"#).await.unwrap();
    assert!(!tapped.is_error && tapped.text.starts_with("Tapped e3."));
    assert!(tapped.text.contains("next.title"));
    assert_eq!(scripted.actions().len(), 1);

    bench.stop().await;
    assert_eq!(
        platform.log().last().map(String::as_str),
        Some("stopDriver")
    );
}

#[tokio::test]
async fn a_refusal_is_an_error_result_and_a_bad_call_throws() {
    let scripted = Arc::new(ScriptedDriver::new(screens()));
    let (engine, _, project) = set_up(&scripted, None, &[]).await;
    let bench = engine.open_device(&project, request()).await.unwrap();

    // A ref nobody handed out: the agent gets an error it can recover from.
    let stale = bench.call("tap", r#"{"ref":"e99"}"#).await.unwrap();
    assert!(stale.is_error);
    assert!(bench.call("no_such_tool", "").await.is_err());
    assert!(bench.call("tap", "[1]").await.is_err());
    assert!(bench.call("tap", "{").await.is_err());
    bench.stop().await;
}

#[tokio::test]
async fn fill_secret_types_the_value_and_never_shows_it() {
    let scripted = Arc::new(ScriptedDriver::new(vec![
        vec![
            Element::new(Role::TextField, "TextField")
                .identifier("pin")
                .label("PIN"),
        ],
        // The field echoes what was typed.
        vec![
            Element::new(Role::TextField, "TextField")
                .identifier("pin")
                .label("482915"),
        ],
    ]));
    let (engine, _, project) = set_up(&scripted, None, &[("SECRET_PIN", "482915")]).await;

    let bench = engine.open_device(&project, request()).await.unwrap();
    bench.call("observe", "").await.unwrap();
    let filled = bench
        .call("fill_secret", r#"{"ref":"e2","name":"PIN"}"#)
        .await
        .unwrap();
    assert!(!filled.is_error && filled.text.contains("${secrets.PIN}"));
    assert!(!filled.text.contains("482915"));
    assert!(
        scripted
            .actions()
            .first()
            .is_some_and(|action| action.contains("482915"))
    );
    let echoed = bench.call("observe", "").await.unwrap();
    assert!(!echoed.text.contains("482915") && echoed.text.contains("${secrets.PIN}"));

    let missing = bench
        .call("fill_secret", r#"{"ref":"e2","name":"NOPE"}"#)
        .await
        .unwrap();
    assert!(missing.is_error);
    bench.stop().await;
}

#[tokio::test]
async fn a_failed_build_leaves_nothing_running() {
    let failure = CrampetError::new(Code::BuildFailed, "no");
    let scripted = Arc::new(ScriptedDriver::new(screens()));
    let (engine, platform, project) = set_up(&scripted, Some(failure), &[]).await;
    assert!(engine.open_device(&project, request()).await.is_err());
    assert_nothing_left_running(&platform.log());
}

#[tokio::test]
async fn an_undeclared_environment_is_refused() {
    let scripted = Arc::new(ScriptedDriver::new(screens()));
    let (engine, platform, project) = set_up(&scripted, None, &[]).await;
    let opened = engine
        .open_device(
            &project,
            DeviceRequest {
                environment: Some("nowhere".to_owned()),
                ..DeviceRequest::default()
            },
        )
        .await;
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
