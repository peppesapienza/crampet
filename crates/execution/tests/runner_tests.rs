//! Ported from `RunnerTests`: `Runner` against a fake app: what each step does, what results and
//! evidence it keeps, and where it stops.

mod support;

use std::collections::{BTreeMap, HashMap};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use async_trait::async_trait;
use crampet_device::{
    AppState, DeviceAlert, DeviceId, DeviceSession, Interruption, SessionTiming, UiDriver,
};
use crampet_execution::{
    AppUnderTest, Configuration, EvidenceKind, FlowSource, RunEvent, RunResult, RunResultStatus,
    Runner, Screenshots, StepPath, StepStatus, StepWarning, Variables,
};
use crampet_flows::{Flow, FlowLibrary};
use crampet_primitives::error::Code;
use crampet_primitives::{CrampetError, FlowId, Platform, Role};
use crampet_projects::ProjectConfig;
use support::{FakeDevice, FakeElement};

const APP: &str = "dev.example.app";
const PASSWORD: &str = "correct horse battery staple";

fn journey() -> HashMap<String, Vec<FakeElement>> {
    let mut screens = HashMap::new();
    screens.insert(
        "welcome".to_owned(),
        vec![FakeElement::button(
            "Sign in",
            Some("welcome.signIn"),
            Some("signIn"),
        )],
    );
    screens.insert(
        "signIn".to_owned(),
        vec![
            FakeElement::field("signIn.email", false),
            FakeElement::field("signIn.password", true),
            FakeElement::button("Continue", None, Some("home")),
        ],
    );
    screens.insert(
        "home".to_owned(),
        vec![
            FakeElement::text("Welcome back", Some("home.greeting")),
            FakeElement {
                label: Some("Settings".to_owned()),
                next: Some("settings".to_owned()),
                ..FakeElement::new(Role::Tab)
            },
            FakeElement::button("Pay", None, Some("pay")),
        ],
    );
    screens.insert(
        "settings".to_owned(),
        vec![FakeElement::button(
            "Sign out",
            Some("settings.signOut"),
            None,
        )],
    );
    screens.insert(
        "pay".to_owned(),
        (1..=20)
            .map(|n| FakeElement::row(&format!("Row {n}")))
            .collect(),
    );
    screens
}

/// A prompt the project lists under `interruptions` in its `crampet.yaml`.
fn rating() -> DeviceAlert {
    DeviceAlert {
        title: Some("Enjoying the app?".to_owned()),
        message: None,
        buttons: vec!["Rate".to_owned(), "Later".to_owned()],
    }
}

fn variables() -> Variables {
    Variables::new(
        HashMap::from([("TEST_USER_EMAIL".to_owned(), "qa@example.com".to_owned())]),
        "run-1",
        "20261012T120000",
        Platform::Ios,
        |name| async move {
            if name == "TEST_USER_PASSWORD" {
                Ok(PASSWORD.to_owned())
            } else {
                Err(CrampetError::new(
                    Code::SecretNotFound,
                    format!("No secret {name}"),
                ))
            }
        },
    )
}

fn fixture_flow() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../fixtures/sample-ios-app/.crampet/flows/auth/sign-in-open-settings.flow.yaml")
}

/// A flow with id `t` (or `id`) and these steps, one flow-style YAML mapping each.
fn flow_with(id: &str, preconditions: Option<&str>, steps: &[&str]) -> Flow {
    let steps: Vec<String> = steps.iter().map(|step| format!("  {step}")).collect();
    let yaml = format!(
        "crampet: 0\nid: {id}\nname: Test\nintent: Test the runner\n{}\nsteps:\n{}",
        preconditions.unwrap_or(""),
        steps.join("\n")
    );
    Flow::parse(&yaml, None).unwrap_or_else(|error| panic!("{error}: {yaml}"))
}

fn flow(steps: &[&str]) -> Flow {
    flow_with("t", None, steps)
}

/// Flows by id, for `runFlow`.
struct FlowList(HashMap<FlowId, Flow>);

#[async_trait]
impl FlowSource for FlowList {
    async fn flow(&self, id: &FlowId) -> Result<Flow, CrampetError> {
        self.0
            .get(id)
            .cloned()
            .ok_or_else(|| CrampetError::new(Code::FlowInvalid, format!("No flow {id}")))
    }
}

fn runner(device: &Arc<FakeDevice>, flows: Vec<Flow>, screenshots: Screenshots) -> Runner {
    Runner::new(
        AppUnderTest {
            app_id: APP.to_owned(),
            build: PathBuf::from("/builds/App.app"),
            is_newly_installed: false,
        },
        DeviceId::new("fake"),
        device.clone(),
        Arc::new(FlowList(
            flows
                .into_iter()
                .map(|flow| (flow.id.clone(), flow))
                .collect(),
        )),
        Configuration {
            default_timeout: Duration::from_secs(1),
            interruptions: vec![Interruption {
                title: rating().title.unwrap(),
                buttons: None,
                press: "Later".to_owned(),
            }],
            screenshots,
        },
    )
}

fn session_with(device: &Arc<FakeDevice>, reuse_window: Option<Duration>) -> DeviceSession {
    let driver: Arc<dyn UiDriver> = device.clone();
    let timing = SessionTiming {
        settle_timeout: Duration::from_millis(100),
        poll_interval: Duration::from_millis(10),
        ..SessionTiming::default()
    };
    let timing = match reuse_window {
        Some(reuse_window) => SessionTiming {
            reuse_window,
            ..timing
        },
        None => timing,
    };
    DeviceSession::with_timing(APP, driver, timing)
}

fn session(device: &Arc<FakeDevice>) -> DeviceSession {
    session_with(device, None)
}

async fn run_with(flow: &Flow, device: &Arc<FakeDevice>, flows: Vec<Flow>) -> RunResult {
    runner(device, flows, Screenshots::Divergence)
        .run(flow, &session(device), &variables(), &|_| {})
        .await
}

async fn run(flow: &Flow, device: &Arc<FakeDevice>) -> RunResult {
    run_with(flow, device, Vec::new()).await
}

fn device(start: &str) -> Arc<FakeDevice> {
    Arc::new(FakeDevice::new(journey(), start))
}

fn paths(result: &RunResult) -> Vec<String> {
    result
        .steps
        .iter()
        .map(|step| step.path.to_string())
        .collect()
}

fn error_code(result: &RunResult) -> Option<Code> {
    result.divergence.as_ref().map(|d| d.error.code)
}

fn error_message(result: &RunResult) -> String {
    result
        .divergence
        .as_ref()
        .map_or_default(|d| d.error.message.clone())
}

#[tokio::test]
async fn runs_the_fixture_flow() {
    let source = std::fs::read_to_string(fixture_flow()).unwrap();
    let flow = Flow::parse(&source, Some("sign-in-open-settings.flow.yaml")).unwrap();
    let device = Arc::new(FakeDevice::new(journey(), "welcome").app_state(AppState::NotRunning));
    let events = Mutex::new(Vec::new());

    let result = runner(&device, Vec::new(), Screenshots::Divergence)
        .run(&flow, &session(&device), &variables(), &|event| {
            events.lock().unwrap().push(event);
        })
        .await;

    assert_eq!(result.status, RunResultStatus::Passed);
    assert!(result.divergence.is_none());
    assert_eq!(paths(&result), ["s1", "s2", "s3", "s4", "s5", "s6"]);
    assert!(
        result
            .steps
            .iter()
            .all(|step| step.status == StepStatus::Passed && step.warnings.is_empty())
    );
    assert!(
        result
            .steps
            .iter()
            .all(|step| step.snapshot.is_some() && step.screenshot.is_none())
    );
    assert_eq!(
        device.log(),
        [
            "prevent system prompts",
            "uninstall",
            "install App.app",
            "launch -crampetTestMode -crampetDisableAnimations",
            r#"tap identifier="welcome.signIn""#,
            r#"type replacing into identifier="signIn.email""#,
            r#"type replacing into identifier="signIn.password""#,
            r#"tap type=button label="Continue""#,
            r#"tap type=tab label="Settings""#,
        ]
    );
    assert_eq!(
        device.value("signIn.email").as_deref(),
        Some("qa@example.com")
    );
    assert_eq!(device.value("signIn.password").as_deref(), Some(PASSWORD));
    assert_eq!(events.lock().unwrap().len(), 12);

    // The secret was typed, but nothing the run reports holds it: the field's value is redacted.
    let password = result.steps[2]
        .snapshot
        .as_ref()
        .and_then(|snapshot| {
            snapshot
                .root
                .children
                .iter()
                .find(|node| node.identifier.as_deref() == Some("signIn.password"))
                .cloned()
        })
        .unwrap();
    assert_eq!(
        password.value.as_deref(),
        Some("${secrets.TEST_USER_PASSWORD}")
    );
    let reported = serde_json::to_string(&result).unwrap();
    assert!(!reported.contains(PASSWORD));
    assert!(!format!("{:?}", events.lock().unwrap()).contains(PASSWORD));
}

/// As Engine wires `crampet run --env local`: the environment crampet.yaml declares, and the
/// values its gitignored env/local.env gives (D39–D41). Reading that file is the Secrets
/// adapter's, not ported yet (#278's report): the values are given here as it would give them.
#[tokio::test]
async fn the_fixture_flow_runs_in_its_environment() {
    let fixture = fixture_flow().ancestors().nth(4).unwrap().to_path_buf();
    let config = ProjectConfig::from_yaml_text(
        &std::fs::read_to_string(fixture.join(".crampet/crampet.yaml")).unwrap(),
        None,
    )
    .unwrap();
    let declaration = config.environment("local").unwrap();
    let file: HashMap<&str, &str> = HashMap::from([
        ("TEST_USER_EMAIL", "qa@example.com"),
        ("TEST_USER_PASSWORD", PASSWORD),
    ]);
    let values: HashMap<String, String> = declaration
        .vars
        .iter()
        .filter_map(|name| Some((name.clone(), (*file.get(name.as_str())?).to_owned())))
        .collect();
    let secrets: HashMap<String, String> = declaration
        .secrets
        .iter()
        .filter_map(|name| Some((name.clone(), (*file.get(name.as_str())?).to_owned())))
        .collect();
    let variables = Variables::new(
        values,
        "run-1",
        "20261012T120000",
        Platform::Ios,
        move |name| {
            let value = secrets.get(&name).cloned();
            async move {
                value.ok_or_else(|| {
                    CrampetError::new(Code::SecretNotFound, format!("No secret {name}"))
                })
            }
        },
    );
    let library = FlowLibrary::from_files(&BTreeMap::from([(
        "auth/sign-in-open-settings.flow.yaml".to_owned(),
        std::fs::read_to_string(fixture_flow()).unwrap(),
    )]))
    .unwrap();
    let selection = library.selecting(&[], &[], Some("local")).unwrap();
    variables.check(&selection.flows, &library).unwrap();
    let flow = selection.flows.first().unwrap();
    let device = Arc::new(FakeDevice::new(journey(), "welcome").app_state(AppState::NotRunning));
    let events = Mutex::new(Vec::new());

    let result = runner(&device, Vec::new(), Screenshots::Divergence)
        .run(flow, &session(&device), &variables, &|event| {
            events.lock().unwrap().push(event);
        })
        .await;

    assert_eq!(result.status, RunResultStatus::Passed);
    assert_eq!(
        device.value("signIn.email").as_deref(),
        Some("qa@example.com")
    );
    assert_eq!(device.value("signIn.password").as_deref(), Some(PASSWORD));
    let reported = serde_json::to_string(&result).unwrap();
    assert!(!reported.contains(PASSWORD));
    assert!(!format!("{:?}", events.lock().unwrap()).contains(PASSWORD));
}

#[tokio::test]
async fn a_fallback_match_passes_with_drift() {
    let flow = flow(&[
        r#"- { id: s1, intent: Start, tapOn: { selector: { id: welcome.start }, fallbacks: [{ label: "Sign in" }] } }"#,
    ]);
    let result = run(&flow, &device("welcome")).await;
    assert_eq!(result.status, RunResultStatus::Passed);
    assert_eq!(
        result.steps[0].warnings,
        [StepWarning::SelectorDrift { fallback: 0 }]
    );
}

#[tokio::test]
async fn a_failing_step_stops_the_run_with_evidence() {
    let flow = flow(&[
        r#"- { id: s1, intent: Start, tapOn: { selector: { label: "Sign in" } } }"#,
        r"- { id: s2, intent: Home shows, assertVisible: { selector: { id: home.greeting } }, timeoutMs: 200 }",
        r#"- { id: s3, intent: Never runs, tapOn: { selector: { label: "Continue" } } }"#,
    ]);
    let device = device("welcome");
    let result = run(&flow, &device).await;

    assert_eq!(result.status, RunResultStatus::Failed);
    let statuses: Vec<StepStatus> = result.steps.iter().map(|s| s.status).collect();
    assert_eq!(statuses, [StepStatus::Passed, StepStatus::Failed]);
    let divergence = result.divergence.unwrap();
    assert_eq!(divergence.path.to_string(), "s2");
    assert_eq!(divergence.intent, "Home shows");
    assert_eq!(divergence.error.code, Code::TargetNotFound);
    assert!(
        divergence
            .error
            .message
            .contains(r#"{ id: "home.greeting" }"#)
    );
    assert!(divergence.snapshot.is_some() && divergence.screenshot.is_some());
    assert!(divergence.app_state == Some(AppState::Foreground) && divergence.crash.is_none());
    assert!(!device.log().iter().any(|line| line.contains("Continue")));
}

#[tokio::test]
async fn an_optional_step_that_does_not_show_is_skipped() {
    let flow = flow(&[
        r#"- { id: s1, intent: Dismiss the tip, tapOn: { selector: { label: "Got it" } }, optional: true, timeoutMs: 100 }"#,
        r#"- { id: s2, intent: Start, tapOn: { selector: { label: "Sign in" } } }"#,
    ]);
    let result = run(&flow, &device("welcome")).await;
    assert_eq!(result.status, RunResultStatus::Passed);
    let statuses: Vec<StepStatus> = result.steps.iter().map(|s| s.status).collect();
    assert_eq!(statuses, [StepStatus::Skipped, StepStatus::Passed]);
    assert_eq!(
        result.steps[0].error.as_ref().map(|e| e.code),
        Some(Code::TargetNotFound)
    );
}

#[tokio::test]
async fn a_known_interruption_is_answered_and_recorded() {
    let device = Arc::new(FakeDevice::new(journey(), "signIn").prompts(&[("home", rating())]));
    let flow = flow(&[
        r#"- { id: s1, intent: Submit, tapOn: { selector: { label: "Continue" } } }"#,
        r#"- { id: s2, intent: Open Settings, tapOn: { selector: { label: "Settings" } } }"#,
    ]);
    let result = run(&flow, &device).await;

    // The prompt came up with the tap that left the sign-in screen: that step answers it.
    assert_eq!(result.status, RunResultStatus::Passed);
    let warnings: Vec<Vec<StepWarning>> = result.steps.iter().map(|s| s.warnings.clone()).collect();
    assert_eq!(
        warnings,
        [
            vec![StepWarning::Interruption {
                alert: rating(),
                pressed: "Later".to_owned()
            }],
            vec![]
        ]
    );
    assert!(
        device
            .log()
            .contains(&r#"answer "Enjoying the app?" with tapButton("Later")"#.to_owned())
    );
    assert_eq!(device.screen(), "settings");
}

#[tokio::test]
async fn system_prompts_are_prevented_unless_the_flow_shows_them() {
    let save_password = DeviceAlert {
        title: Some("Save Password?".to_owned()),
        message: None,
        buttons: vec!["Not Now".to_owned(), "Save".to_owned()],
    };
    let steps = [
        r#"- { id: s1, intent: Submit, tapOn: { selector: { label: "Continue" } } }"#,
        r#"- { id: s2, intent: Open Settings, tapOn: { selector: { label: "Settings" } } }"#,
    ];
    let preventable = || {
        Arc::new(
            FakeDevice::new(journey(), "signIn").preventable(&[("home", save_password.clone())]),
        )
    };
    let prevented = preventable();
    let result = run(&flow(&steps), &prevented).await;
    assert_eq!(result.status, RunResultStatus::Passed);
    assert!(result.steps.iter().all(|step| step.warnings.is_empty()));
    assert_eq!(prevented.log()[0], "prevent system prompts");

    // Shown, the prompt is the flow's to answer: without a step for it, it's in the way.
    let shown = "preconditions: { systemPrompts: show }";
    let unanswered = run(&flow_with("t", Some(shown), &steps), &preventable()).await;
    assert!(error_message(&unanswered).contains("Save Password?"));

    let answered = preventable();
    let third = steps[1].replacen("s2", "s3", 1);
    let flow = flow_with(
        "t",
        Some(shown),
        &[
            steps[0],
            "- { id: s2, intent: Keep it unsaved, handleAlert: { action: dismiss } }",
            &third,
        ],
    );
    assert_eq!(run(&flow, &answered).await.status, RunResultStatus::Passed);
    assert_eq!(answered.log()[0], "show system prompts");
    assert!(
        answered
            .log()
            .contains(&r#"answer "Save Password?" with dismiss"#.to_owned())
    );
}

#[tokio::test]
async fn a_called_flow_keeps_its_callers_system_prompts_unless_it_says() {
    let silent = flow_with(
        "silent",
        None,
        &[r#"- { id: s1, intent: Start, tapOn: { selector: { label: "Sign in" } } }"#],
    );
    let showing = flow_with(
        "showing",
        Some("preconditions: { systemPrompts: show }"),
        &[
            r#"- { id: s1, intent: Email, inputText: { selector: { id: signIn.email }, text: "a" } }"#,
        ],
    );
    let flow = flow_with(
        "t",
        Some("preconditions: { systemPrompts: show }"),
        &[
            "- { id: s1, intent: Call silent, runFlow: { ref: silent } }",
            "- { id: s2, intent: Call showing, runFlow: { ref: showing } }",
        ],
    );
    let device = device("welcome");
    assert_eq!(
        run_with(&flow, &device, vec![silent, showing]).await.status,
        RunResultStatus::Passed
    );
    // The flow shows them; `silent` says nothing, so it doesn't switch them back off.
    let prompts: Vec<String> = device
        .log()
        .into_iter()
        .filter(|line| line.ends_with("system prompts"))
        .collect();
    assert_eq!(prompts, ["show system prompts", "show system prompts"]);
}

#[tokio::test]
async fn a_tap_a_prompt_swallowed_is_done_again() {
    let mut screens = journey();
    screens.get_mut("home").unwrap()[1].prompt = Some(rating());
    let device = Arc::new(FakeDevice::new(screens, "home"));
    let flow = flow(&[
        r#"- { id: s1, intent: Open Settings, tapOn: { selector: { role: tab, label: "Settings" } } }"#,
    ]);
    let result = run(&flow, &device).await;

    assert_eq!(result.status, RunResultStatus::Passed);
    assert_eq!(
        result.steps[0].warnings,
        [StepWarning::Interruption {
            alert: rating(),
            pressed: "Later".to_owned()
        }]
    );
    assert_eq!(
        device
            .log()
            .iter()
            .filter(|line| line.starts_with("tap"))
            .count(),
        2
    );
    assert_eq!(device.screen(), "settings");
}

fn prefixes(lines: &[String], length: usize) -> Vec<String> {
    lines
        .iter()
        .map(|line| line.chars().take(length).collect())
        .collect()
}

#[tokio::test]
async fn a_refused_tap_is_retried_within_the_timeout() {
    let mut screens = journey();
    screens.get_mut("welcome").unwrap()[0].refuses_once = true;
    let device = Arc::new(FakeDevice::new(screens, "welcome"));
    let flow = flow(&[r#"- { id: s1, intent: Start, tapOn: { selector: { label: "Sign in" } } }"#]);
    let result = run(&flow, &device).await;

    assert_eq!(result.status, RunResultStatus::Passed);
    assert_eq!(prefixes(&device.log()[1..], 6), ["refuse", "tap id"]);
    assert_eq!(device.screen(), "signIn");
}

#[tokio::test]
async fn a_step_after_an_action_starts_from_the_screen_it_ended_on() {
    let flow = flow(&[
        r#"- { id: s1, intent: Start, tapOn: { selector: { label: "Sign in" } } }"#,
        r#"- { id: s2, intent: Form, assertVisible: { selector: { label: "Continue" } } }"#,
    ]);
    let mut asked = HashMap::new();
    for reuse_window in [Duration::ZERO, Duration::from_secs(60)] {
        let device = device("welcome");
        let session = session_with(&device, Some(reuse_window));
        let result = runner(&device, Vec::new(), Screenshots::Divergence)
            .run(&flow, &session, &variables(), &|_| {})
            .await;
        assert_eq!(result.status, RunResultStatus::Passed);
        asked.insert(reuse_window, device.snapshots());
    }
    // s2 finds "Continue" on the screen s1's tap settled on.
    assert_eq!(asked[&Duration::from_secs(60)], asked[&Duration::ZERO] - 1);
}

/// The journey with a title on the sign-in screen and its Continue button (at y 280 once still)
/// sliding into place over `snapshots` snapshots, 10 points each.
fn journey_with_a_moving_button(snapshots: usize) -> HashMap<String, Vec<FakeElement>> {
    let mut screens = journey();
    let sign_in = screens.get_mut("signIn").unwrap();
    sign_in.insert(
        0,
        FakeElement::text("Enter your details", Some("signIn.title")),
    );
    sign_in[3].moves_until_snapshot = snapshots;
    screens
}

#[tokio::test]
async fn a_target_that_keeps_moving_is_not_acted_on_until_it_holds_still() {
    let device = Arc::new(FakeDevice::new(journey_with_a_moving_button(5), "welcome"));
    let flow = flow(&[
        r#"- { id: s1, intent: Start, tapOn: { selector: { label: "Sign in" } } }"#,
        r#"- { id: s2, intent: Submit, tapOn: { selector: { label: "Continue" } } }"#,
    ]);
    let result = run(&flow, &device).await;

    assert_eq!(result.status, RunResultStatus::Passed);
    // At rest from the fifth snapshot on: the tap used the frame two snapshots in a row agreed
    // on.
    assert_eq!(device.tapped_frames().last().map(|f| f.y), Some(330.0));
    assert_eq!(device.screen(), "home");
}

#[tokio::test]
async fn a_target_that_never_holds_still_fails_the_step_without_being_tapped() {
    let device = Arc::new(FakeDevice::new(
        journey_with_a_moving_button(usize::MAX),
        "welcome",
    ));
    let flow = flow(&[
        r#"- { id: s1, intent: Start, tapOn: { selector: { label: "Sign in" } } }"#,
        r#"- { id: s2, intent: Submit, tapOn: { selector: { label: "Continue" } }, timeoutMs: 300 }"#,
    ]);
    let result = run(&flow, &device).await;

    assert_eq!(result.status, RunResultStatus::Failed);
    assert_eq!(error_code(&result), Some(Code::TargetNotFound));
    assert_eq!(device.tapped_frames().len(), 1, "only the first tap");
    assert_eq!(device.screen(), "signIn");
}

#[tokio::test]
async fn a_screen_committed_settled_is_enough_to_act_on() {
    // assertText polls, so what it commits counts as settled: the tap after it doesn't wait for
    // a second sighting of the still moving button, and uses the frame that snapshot showed.
    let device = Arc::new(FakeDevice::new(journey_with_a_moving_button(50), "welcome"));
    let flow = flow(&[
        r#"- { id: s1, intent: Start, tapOn: { selector: { label: "Sign in" } } }"#,
        r#"- { id: s2, intent: Title, assertText: { selector: { id: signIn.title }, contains: "details" } }"#,
        r#"- { id: s3, intent: Submit, tapOn: { selector: { label: "Continue" } } }"#,
    ]);
    let session = session_with(&device, Some(Duration::from_secs(60)));
    let result = runner(&device, Vec::new(), Screenshots::Divergence)
        .run(&flow, &session, &variables(), &|_| {})
        .await;

    assert_eq!(result.status, RunResultStatus::Passed);
    // Snapshot 1 is s1's find, 2 its tap's first change, 3 and 4 s2's (a check after a first
    // change holds on two): 280 + 4 × 10.
    assert_eq!(device.tapped_frames().last().map(|f| f.y), Some(320.0));
}

#[tokio::test]
async fn an_assertion_after_an_action_waits_for_its_target_to_hold_still() {
    // The tap ends on a screen that's still moving, where an element of the outgoing one could
    // match too: one sighting isn't enough to pass on.
    let device = Arc::new(FakeDevice::new(journey_with_a_moving_button(5), "welcome"));
    let flow = flow(&[
        r#"- { id: s1, intent: Start, tapOn: { selector: { label: "Sign in" } } }"#,
        r#"- { id: s2, intent: Form, assertVisible: { selector: { label: "Continue" } } }"#,
    ]);
    let result = run(&flow, &device).await;

    assert_eq!(result.status, RunResultStatus::Passed);
    // Snapshot 1 is s1's find, 2 its tap's first change; the button is at rest from the fifth.
    assert!(device.snapshots() >= 6);
}

#[tokio::test]
async fn an_assertion_on_a_target_that_never_holds_still_fails() {
    let device = Arc::new(FakeDevice::new(
        journey_with_a_moving_button(usize::MAX),
        "welcome",
    ));
    let flow = flow(&[
        r#"- { id: s1, intent: Start, tapOn: { selector: { label: "Sign in" } } }"#,
        r#"- { id: s2, intent: Form, assertVisible: { selector: { label: "Continue" } }, timeoutMs: 300 }"#,
    ]);
    let result = run(&flow, &device).await;

    assert_eq!(result.status, RunResultStatus::Failed);
    assert_eq!(error_code(&result), Some(Code::TargetNotFound));
}

#[tokio::test]
async fn a_settled_screen_never_stands_for_an_absence() {
    // "Sign in" isn't on the screen the tap settled on, but only a new snapshot can say it's
    // gone.
    let flow = flow(&[
        r#"- { id: s1, intent: Start, tapOn: { selector: { label: "Sign in" } } }"#,
        r#"- { id: s2, intent: Left, assertNotVisible: { selector: { label: "Sign in" } } }"#,
    ]);
    let mut asked = HashMap::new();
    for reuse_window in [Duration::ZERO, Duration::from_secs(60)] {
        let device = device("welcome");
        let session = session_with(&device, Some(reuse_window));
        let result = runner(&device, Vec::new(), Screenshots::Divergence)
            .run(&flow, &session, &variables(), &|_| {})
            .await;
        assert_eq!(result.status, RunResultStatus::Passed);
        asked.insert(reuse_window, device.snapshots());
    }
    assert_eq!(asked[&Duration::from_secs(60)], asked[&Duration::ZERO]);
}

#[tokio::test]
async fn an_absence_after_an_action_holds_on_two_snapshots_in_a_row() {
    // Snapshot 1 is s1's find, 2 its tap's first change; the banner is in from the fourth, so
    // the third alone would have passed s2.
    let mut screens = journey();
    let mut banner = FakeElement::text("Out of stock", Some("home.outOfStock"));
    banner.appears_at_snapshot = 4;
    screens.get_mut("home").unwrap().push(banner);
    let device = Arc::new(FakeDevice::new(screens, "signIn"));
    let flow = flow(&[
        r#"- { id: s1, intent: Submit, tapOn: { selector: { label: "Continue" } } }"#,
        r"- { id: s2, intent: In stock, assertNotVisible: { selector: { id: home.outOfStock } }, timeoutMs: 300 }",
    ]);
    let result = run(&flow, &device).await;

    assert_eq!(result.status, RunResultStatus::Failed);
    assert_eq!(error_code(&result), Some(Code::AssertionFailed));
}

#[tokio::test]
async fn a_text_check_after_an_action_holds_on_two_snapshots_in_a_row() {
    // The outgoing total shows on snapshot 3 alone; from the fourth the screen shows the new one.
    let mut screens = journey();
    let mut old = FakeElement::text("10", Some("home.total"));
    old.gone_at_snapshot = 4;
    let mut new = FakeElement::text("12", Some("home.total"));
    new.appears_at_snapshot = 4;
    screens.get_mut("home").unwrap().extend([old, new]);
    let device = Arc::new(FakeDevice::new(screens, "signIn"));
    let flow = flow(&[
        r#"- { id: s1, intent: Submit, tapOn: { selector: { label: "Continue" } } }"#,
        r#"- { id: s2, intent: Total, assertText: { selector: { id: home.total }, equals: "10" }, timeoutMs: 300 }"#,
    ]);
    let result = run(&flow, &device).await;

    assert_eq!(result.status, RunResultStatus::Failed);
    assert_eq!(error_code(&result), Some(Code::AssertionFailed));
}

#[tokio::test]
async fn drift_is_recorded_only_from_the_match_acted_on() {
    // On the tap's first change only the fallback matches; the button the selector names is in
    // from the third snapshot, and that's what the step taps.
    let mut screens = journey();
    let mut submit = FakeElement::button("Submit", Some("signIn.submit"), Some("home"));
    submit.appears_at_snapshot = 3;
    screens.get_mut("signIn").unwrap().push(submit);
    let device = Arc::new(FakeDevice::new(screens, "welcome"));
    let flow = flow(&[
        r#"- { id: s1, intent: Start, tapOn: { selector: { label: "Sign in" } } }"#,
        r#"- { id: s2, intent: Submit, tapOn: { selector: { id: signIn.submit }, fallbacks: [{ label: "Continue" }] } }"#,
    ]);
    let result = run(&flow, &device).await;

    assert_eq!(result.status, RunResultStatus::Passed);
    assert_eq!(result.steps.last().unwrap().warnings, []);
    assert_eq!(
        device.tapped_frames().last().map(|f| f.y),
        Some(280.0),
        "Submit, below Continue"
    );
}

#[tokio::test]
async fn another_element_in_the_same_spot_does_not_confirm_a_target() {
    // Snapshot 2, the tap's first change, has the outgoing Continue (the fallback) where Submit
    // shows from snapshot 3: the same frame, but not the same element, so a fourth confirms it.
    let mut screens = journey();
    let sign_in = screens.get_mut("signIn").unwrap();
    sign_in[2].gone_at_snapshot = 3;
    let mut submit = FakeElement::button("Submit", Some("signIn.submit"), Some("home"));
    submit.appears_at_snapshot = 3;
    sign_in.push(submit);
    let device = Arc::new(FakeDevice::new(screens, "welcome"));
    let flow = flow(&[
        r#"- { id: s1, intent: Start, tapOn: { selector: { label: "Sign in" } } }"#,
        r#"- { id: s2, intent: Submit, tapOn: { selector: { id: signIn.submit }, fallbacks: [{ label: "Continue" }] } }"#,
    ]);
    let result = run(&flow, &device).await;

    assert_eq!(result.status, RunResultStatus::Passed);
    // 1 is s1's find, 2 its tap's change, 3 and 4 s2's find, 5 its tap's change.
    assert_eq!(device.snapshots(), 5);
}

#[tokio::test]
async fn an_absence_after_an_action_passes_with_a_timeout_shorter_than_a_snapshot() {
    let flow = flow(&[
        r#"- { id: s1, intent: Start, tapOn: { selector: { label: "Sign in" } } }"#,
        r#"- { id: s2, intent: Left, assertNotVisible: { selector: { label: "Sign in" } }, timeoutMs: 30 }"#,
    ]);
    let device =
        Arc::new(FakeDevice::new(journey(), "welcome").snapshot_takes(Duration::from_millis(50)));
    let result = run(&flow, &device).await;

    assert_eq!(result.status, RunResultStatus::Passed);
}

#[tokio::test]
async fn a_scroll_after_an_action_starts_from_a_quiet_screen() {
    // Snapshot 2 is the tap's first change; the button is at rest from the fifth, and the scroll
    // reads the screen only once two snapshots agree.
    let device = Arc::new(FakeDevice::new(journey_with_a_moving_button(5), "welcome"));
    let flow = flow(&[
        r#"- { id: s1, intent: Start, tapOn: { selector: { label: "Sign in" } } }"#,
        r#"- { id: s2, intent: Form, scrollUntilVisible: { selector: { label: "Continue" } } }"#,
    ]);
    let result = run(&flow, &device).await;

    assert_eq!(result.status, RunResultStatus::Passed);
    assert!(device.snapshots() >= 6);
}

#[tokio::test]
async fn a_refused_tap_on_a_reused_screen_is_found_again_on_a_new_one() {
    let mut screens = journey();
    screens.get_mut("signIn").unwrap()[2].refuses_once = true;
    let device = Arc::new(FakeDevice::new(screens, "welcome"));
    let flow = flow(&[
        r#"- { id: s1, intent: Start, tapOn: { selector: { label: "Sign in" } } }"#,
        r#"- { id: s2, intent: Submit, tapOn: { selector: { label: "Continue" } } }"#,
    ]);
    let session = session_with(&device, Some(Duration::from_secs(60)));
    let result = runner(&device, Vec::new(), Screenshots::Divergence)
        .run(&flow, &session, &variables(), &|_| {})
        .await;

    assert_eq!(result.status, RunResultStatus::Passed);
    let log = device.log();
    assert_eq!(prefixes(&log[log.len() - 2..], 6), ["refuse", "tap ty"]);
    assert_eq!(device.screen(), "home");
}

#[tokio::test]
async fn an_unknown_prompt_fails_the_waiting_step() {
    let paste = DeviceAlert {
        title: Some("“App” would like to paste".to_owned()),
        message: None,
        buttons: vec!["Don’t Allow".to_owned(), "Allow".to_owned()],
    };
    let device = Arc::new(FakeDevice::new(journey(), "signIn").prompts(&[("home", paste)]));
    let flow = flow(&[
        r#"- { id: s1, intent: Submit, tapOn: { selector: { label: "Continue" } } }"#,
        r#"- { id: s2, intent: Open Settings, tapOn: { selector: { label: "Settings" } } }"#,
    ]);
    let result = run(&flow, &device).await;

    assert_eq!(result.status, RunResultStatus::Failed);
    let error = result.divergence.unwrap().error;
    assert_eq!(error.code, Code::TargetNotFound);
    assert!(
        error
            .message
            .contains(r#""“App” would like to paste" with buttons "Don’t Allow", "Allow""#)
    );
    assert!(!device.log().iter().any(|line| line.starts_with("answer")));
}

#[tokio::test]
async fn a_called_flow_runs_its_preconditions_with_the_callers_vars() {
    let sign_in = flow_with(
        "auth.sign-in",
        Some("preconditions:\n  launchApp: { clearState: true }\n  permissions: { photos: allow }"),
        &[
            r#"- { id: s1, intent: Start, tapOn: { selector: { label: "Sign in" } } }"#,
            r#"- { id: s2, intent: Email, inputText: { selector: { id: signIn.email }, text: "${vars.EMAIL}" } }"#,
        ],
    );
    let flow = flow(&[
        r#"- { id: s1, intent: Be on sign-in, runFlow: { ref: auth.sign-in, vars: { EMAIL: "x+${run.id}@example.com" } } }"#,
        r#"- { id: s2, intent: Append, inputText: { text: "!", mode: append } }"#,
    ]);
    let device = device("home");
    let result = run_with(&flow, &device, vec![sign_in]).await;

    assert_eq!(result.status, RunResultStatus::Passed);
    assert_eq!(paths(&result), ["s1/s1", "s1/s2", "s1", "s2"]);
    let flows: Vec<&str> = result.steps.iter().map(|s| s.flow_id.as_str()).collect();
    assert_eq!(flows, ["auth.sign-in", "auth.sign-in", "t", "t"]);
    assert!(result.steps[2].snapshot.is_none());
    assert_eq!(
        device.log()[..5],
        [
            "prevent system prompts",
            "uninstall",
            "install App.app",
            "permission photos granted",
            "launch ",
        ]
    );
    assert_eq!(
        device.value("signIn.email").as_deref(),
        Some("x+run-1@example.com!")
    );
}

#[tokio::test]
async fn flows_that_call_each_other_end_in_an_error() {
    let a = flow_with(
        "loop.a",
        None,
        &["- { id: s1, intent: B, runFlow: { ref: loop.b } }"],
    );
    let b = flow_with(
        "loop.b",
        None,
        &["- { id: s1, intent: A, runFlow: { ref: loop.a } }"],
    );
    let result = run_with(&a, &device("welcome"), vec![a.clone(), b]).await;
    assert_eq!(result.status, RunResultStatus::Error);
    let divergence = result.divergence.unwrap();
    assert_eq!(divergence.path.to_string(), "s1/s1");
    assert_eq!(divergence.error.code, Code::FlowInvalid);
    assert!(
        divergence
            .error
            .message
            .contains("loop.a → loop.b → loop.a")
    );
}

#[tokio::test]
async fn assert_text_compares_what_the_element_shows() {
    let device = device("home");
    let passing = flow(&[
        r#"- { id: s1, intent: Greeting, assertText: { selector: { id: home.greeting }, contains: "back" } }"#,
    ]);
    assert_eq!(run(&passing, &device).await.status, RunResultStatus::Passed);

    let failing = flow(&[
        r#"- { id: s1, intent: Greeting, assertText: { selector: { id: home.greeting }, equals: "Welcome" }, timeoutMs: 100 }"#,
    ]);
    let result = run(&failing, &device).await;
    assert_eq!(result.status, RunResultStatus::Failed);
    assert_eq!(error_code(&result), Some(Code::AssertionFailed));
    assert!(error_message(&result).contains(r#"shows "Welcome back", not "Welcome""#));
}

#[tokio::test]
async fn assert_not_visible_waits_for_the_element_to_go() {
    let device = device("home");
    let gone = flow(&[
        r#"- { id: s1, intent: No sign-in, assertNotVisible: { selector: { label: "Sign in" } } }"#,
    ]);
    assert_eq!(run(&gone, &device).await.status, RunResultStatus::Passed);

    let shown = flow(&[
        r#"- { id: s1, intent: No Pay, assertNotVisible: { selector: { label: "Pay" } }, timeoutMs: 100 }"#,
    ]);
    let result = run(&shown, &device).await;
    assert_eq!(error_code(&result), Some(Code::AssertionFailed));
}

#[tokio::test]
async fn scroll_until_visible_scrolls_to_the_target_or_the_end() {
    let device = device("pay");
    let reachable = flow(&[
        r#"- { id: s1, intent: Find row 18, scrollUntilVisible: { selector: { text: "Row 18" } } }"#,
    ]);
    assert_eq!(
        run(&reachable, &device).await.status,
        RunResultStatus::Passed
    );
    // 20 rows of 60 points from y 100 on an 800-point screen: two 280-point swipes show row 18.
    assert_eq!(
        device.log().iter().filter(|line| *line == "swipe").count(),
        2
    );

    let missing = flow(&[
        r#"- { id: s1, intent: Find row 99, scrollUntilVisible: { selector: { text: "Row 99" } } }"#,
    ]);
    let result = run(&missing, &device).await;
    assert_eq!(error_code(&result), Some(Code::TargetNotFound));
    assert!(error_message(&result).contains("reached the end"));
}

#[tokio::test]
async fn scroll_until_visible_reports_an_ambiguous_target_at_the_end() {
    let mut screens = journey();
    screens
        .get_mut("pay")
        .unwrap()
        .push(FakeElement::row("Row 20"));
    let device = Arc::new(FakeDevice::new(screens, "pay"));
    let twice = flow(&[
        r#"- { id: s1, intent: Find row 20, scrollUntilVisible: { selector: { text: "Row 20" } } }"#,
    ]);
    let result = run(&twice, &device).await;
    assert_eq!(error_code(&result), Some(Code::AmbiguousSelector));
    assert!(error_message(&result).starts_with("2 elements on screen match"));
}

#[tokio::test]
async fn a_crash_is_in_the_divergence() {
    let mut screens = journey();
    screens.get_mut("home").unwrap().push(FakeElement {
        label: Some("Crash".to_owned()),
        crashes: true,
        ..FakeElement::new(Role::Button)
    });
    let device = Arc::new(FakeDevice::new(screens, "home"));
    let flow = flow(&[
        r#"- { id: s1, intent: Crash it, tapOn: { selector: { label: "Crash" } } }"#,
        r#"- { id: s2, intent: Settings, tapOn: { selector: { label: "Settings" } } }"#,
    ]);
    let result = run(&flow, &device).await;

    assert_eq!(result.status, RunResultStatus::Failed);
    let divergence = result.divergence.unwrap();
    // The tap's own settling finds the app gone.
    assert_eq!(divergence.path.to_string(), "s1");
    assert_eq!(divergence.error.code, Code::AppNotRunning);
    assert_eq!(divergence.app_state, Some(AppState::NotRunning));
    assert_eq!(
        divergence
            .crash
            .and_then(|crash| crash.exception)
            .as_deref(),
        Some("EXC_BREAKPOINT (SIGTRAP)")
    );
}

#[tokio::test]
async fn a_missing_variable_in_the_preconditions_is_an_error() {
    let flow = flow_with(
        "t",
        Some(r#"preconditions: { launchApp: { arguments: ["-user", "${vars.USER}"] } }"#),
        &[r#"- { id: s1, intent: Start, tapOn: { selector: { label: "Sign in" } } }"#],
    );
    let result = run(&flow, &device("welcome")).await;
    assert_eq!(result.status, RunResultStatus::Error);
    assert_eq!(result.steps, [] as [crampet_execution::StepResult; 0]);
    let divergence = result.divergence.unwrap();
    assert_eq!(divergence.path, StepPath::PRECONDITIONS);
    assert_eq!(divergence.error.code, Code::InvalidArguments);
}

#[tokio::test]
async fn every_step_screenshots_when_configured() {
    let flow = flow(&[
        r#"- { id: s1, intent: Sign out, tapOn: { selector: { label: "Sign out" } } }"#,
        "- { id: s2, intent: Hide the keyboard, hideKeyboard: {} }",
    ]);
    let device = device("settings");
    let result = runner(&device, Vec::new(), Screenshots::EveryStep)
        .run(&flow, &session(&device), &variables(), &|_| {})
        .await;
    assert!(result.steps.iter().all(|step| step.screenshot.is_some()));
    // The fake's Sign out goes nowhere: the tap changed nothing.
    assert_eq!(result.steps[0].warnings, [StepWarning::NoEffect]);
}

#[tokio::test]
async fn evidence_is_named_in_run_order() {
    let sign_in = flow_with(
        "auth.sign-in",
        None,
        &[r#"- { id: s1, intent: Start, tapOn: { selector: { label: "Sign in" } } }"#],
    );
    let flow = flow_with(
        "pay.card",
        None,
        &[
            "- { id: s1, intent: Sign in, runFlow: { ref: auth.sign-in } }",
            r#"- { id: s2, intent: Missing, tapOn: { selector: { label: "Nope" } }, timeoutMs: 100 }"#,
        ],
    );
    let result = run_with(&flow, &device("welcome"), vec![sign_in]).await;

    let files = result.evidence_files(1);
    let paths: Vec<&str> = files.iter().map(|file| file.path.as_str()).collect();
    assert_eq!(
        paths,
        [
            "pay.card/001-s1~s1.snapshot.json",
            // 002 is the runFlow step, which keeps no evidence of its own.
            "pay.card/003-s2.snapshot.json",
            "pay.card/divergence.snapshot.json",
            "pay.card/divergence.png",
        ]
    );
    let kinds: Vec<EvidenceKind> = paths.iter().map(|path| EvidenceKind::new(path)).collect();
    assert_eq!(
        kinds,
        [
            EvidenceKind::Step,
            EvidenceKind::Step,
            EvidenceKind::Divergence,
            EvidenceKind::Divergence,
        ]
    );
    assert_eq!(EvidenceKind::new("pay.card/crash.ips"), EvidenceKind::Crash);
}

/// Not in the Swift suite: events say when each step starts and finishes, in order.
#[tokio::test]
async fn events_follow_the_steps() {
    let flow = flow(&[r#"- { id: s1, intent: Start, tapOn: { selector: { label: "Sign in" } } }"#]);
    let device = device("welcome");
    let events = Mutex::new(Vec::new());
    runner(&device, Vec::new(), Screenshots::Divergence)
        .run(&flow, &session(&device), &variables(), &|event| {
            events.lock().unwrap().push(event);
        })
        .await;
    let events = events.into_inner().unwrap();
    assert!(matches!(&events[0], RunEvent::StepStarted { intent, .. } if intent == "Start"));
    assert!(
        matches!(&events[1], RunEvent::StepFinished(step) if step.status == StepStatus::Passed)
    );
}

#[tokio::test(start_paused = true)]
async fn scroll_until_visible_waits_out_a_list_that_grows_late_at_its_end() {
    let mut screens = journey();
    let mut late = FakeElement::row("Row 21");
    // The third swipe moves nothing, at about snapshot 7; each snapshot and poll take 150 ms,
    // so row 21 shows 1.5 s later.
    late.appears_at_snapshot = 17;
    screens.get_mut("pay").unwrap().push(late);
    let device =
        Arc::new(FakeDevice::new(screens, "pay").snapshot_takes(Duration::from_millis(50)));
    let driver: Arc<dyn UiDriver> = device.clone();
    let session = DeviceSession::with_timing(APP, driver, SessionTiming::default());
    let flow = flow(&[
        r#"- { id: s1, intent: Find row 21, scrollUntilVisible: { selector: { text: "Row 21" } } }"#,
    ]);
    let result = runner(&device, Vec::new(), Screenshots::Divergence)
        .run(&flow, &session, &variables(), &|_| {})
        .await;
    assert_eq!(result.status, RunResultStatus::Passed);
}
