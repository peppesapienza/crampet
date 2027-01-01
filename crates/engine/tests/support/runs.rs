//! The fixture project and fake platform that the run and session suites share.

use std::collections::BTreeMap;
use std::sync::Arc;
use std::time::Duration;

use async_trait::async_trait;
use crampet_device::{ActionOutcome, AppState, ElementAction, ElementTarget, Snapshot, UiDriver};
use crampet_device_test_support::{Element, ScreenOnlyDriver, ScriptedDriver, ui_driver};
use crampet_engine::session_event::{SessionEntry, SessionEvent, SessionState};
use crampet_engine::{Engine, RunHandle, RunRequest};

use crampet_primitives::error::Code;
use crampet_primitives::{CrampetError, FlowId, Role};
use crampet_projects::Project;

use super::{FakePlatform, collect, sim_1};

/// Home, with a button to the next screen, then the next screen.
pub fn screens() -> Vec<Vec<Element>> {
    vec![
        vec![
            Element::new(Role::StaticText, "StaticText")
                .identifier("home.title")
                .label("Home"),
            Element::new(Role::Button, "Button")
                .identifier("home.next")
                .label("Next"),
        ],
        vec![
            Element::new(Role::StaticText, "StaticText")
                .identifier("next.title")
                .label("Next screen"),
        ],
    ]
}

/// A flow of one step that waits 200 ms at most.
pub fn flow(id: &str, step: &str, env: Option<&str>) -> String {
    let env = env.map_or_else(String::new, |env| format!("env: [{env}]\n"));
    format!(
        "crampet: 0
id: {id}
name: {id}
intent: Check {id}
{env}steps:
  - id: s1
    intent: Check it
    {step}
    timeoutMs: 200
"
    )
}

pub fn flows() -> BTreeMap<String, String> {
    BTreeMap::from([
        (
            "a/home.flow.yaml".to_owned(),
            r#"crampet: 0
id: a.home
name: Home
intent: Go from Home to the next screen
steps:
  - id: s1
    intent: Home shows its title
    assertVisible:
      selector: { id: "home.title" }
    timeoutMs: 200
  - id: s2
    intent: Go to the next screen
    tapOn:
      selector: { id: "home.next" }
"#
            .to_owned(),
        ),
        (
            "b/next.flow.yaml".to_owned(),
            flow(
                "b.next",
                r#"assertVisible: { selector: { id: "next.title" } }"#,
                None,
            ),
        ),
        (
            "c/missing.flow.yaml".to_owned(),
            flow(
                "c.missing",
                r#"assertVisible: { selector: { id: "nowhere" } }"#,
                None,
            ),
        ),
        (
            "d/staging.flow.yaml".to_owned(),
            flow(
                "d.staging",
                r#"assertVisible: { selector: { text: "4321" } }"#,
                Some("staging"),
            ),
        ),
    ])
}

#[derive(Default)]
pub struct Setup {
    pub ui: Option<Arc<dyn UiDriver>>,
    pub build_failure: Option<CrampetError>,
    pub gated: bool,
    pub staging: Option<&'static str>,
    pub extra_flows: BTreeMap<String, String>,
    pub typed: Option<&'static str>,
}

pub async fn set_up(setup: Setup) -> (Engine, FakePlatform, Project) {
    let ui = setup
        .ui
        .unwrap_or_else(|| ui_driver(&Arc::new(ScriptedDriver::new(screens()))));
    let platform = FakePlatform::new(ui, setup.build_failure, setup.gated, setup.typed);
    let engine = super::engine_with(platform.adapters());
    let mut flows = flows();
    flows.extend(setup.extra_flows);
    let root = super::project(setup.staging, &flows);
    let project = engine.open_project(&root).await.unwrap();
    (engine, platform, project)
}

pub fn on_sim_1() -> RunRequest {
    RunRequest {
        device: Some(sim_1()),
        ..RunRequest::default()
    }
}

/// A run of one flow on `sim-1`.
pub fn only(flow: &str) -> RunRequest {
    RunRequest {
        flows: vec![FlowId::new(flow)],
        ..on_sim_1()
    }
}

/// Starts a run and waits for its session to end.
pub async fn run_to_end(
    engine: &Engine,
    project: &Project,
    request: RunRequest,
) -> (RunHandle, Vec<SessionEntry>) {
    let handle = engine.start_run(project, request).await.unwrap();
    let entries = collect(engine.events(&handle.session, 1).await).await;
    (handle, entries)
}

/// The state and error a session ended with.
pub fn end_of(entries: &[SessionEntry]) -> (SessionState, Option<CrampetError>) {
    match entries.last().map(|entry| entry.event.clone()) {
        Some(SessionEvent::StateChanged { state, error }) => (state, error),
        other => panic!("a session ends with a state, not {other:?}"),
    }
}

/// A driver whose screen never comes: a step waits until it's cancelled.
pub struct HangingDriver;

#[async_trait]
impl ScreenOnlyDriver for HangingDriver {
    async fn snapshot(&self, _: &str, _: u64, _: bool) -> Result<Snapshot, CrampetError> {
        tokio::time::sleep(Duration::from_hours(1)).await;
        Err(CrampetError::new(Code::Internal, "cancelled"))
    }

    async fn act(
        &self,
        _: &ElementAction,
        _: &ElementTarget,
        _: &str,
        _: Duration,
    ) -> Result<ActionOutcome, CrampetError> {
        Err(CrampetError::new(Code::Internal, "cancelled"))
    }
}

/// A scripted driver whose app is always in the foreground, as a launched one is.
pub struct Foreground(pub Arc<ScriptedDriver>);

#[async_trait]
impl ScreenOnlyDriver for Foreground {
    async fn app_state(&self, _: &str) -> Result<AppState, CrampetError> {
        Ok(AppState::Foreground)
    }

    async fn snapshot(
        &self,
        app_id: &str,
        generation: u64,
        including_system_surfaces: bool,
    ) -> Result<Snapshot, CrampetError> {
        self.0
            .snapshot(app_id, generation, including_system_surfaces)
            .await
    }

    async fn act(
        &self,
        action: &ElementAction,
        target: &ElementTarget,
        app_id: &str,
        timeout: Duration,
    ) -> Result<ActionOutcome, CrampetError> {
        self.0.act(action, target, app_id, timeout).await
    }
}
