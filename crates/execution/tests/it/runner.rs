//! `Runner` against a fake app: what each step does, what results and
//! evidence it keeps, and where it stops.

use crate::support;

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

/// `run` on a session that reuses its last snapshot for `reuse_window`.
async fn run_reusing(flow: &Flow, device: &Arc<FakeDevice>, reuse_window: Duration) -> RunResult {
    runner(device, Vec::new(), Screenshots::Divergence)
        .run(
            flow,
            &session_with(device, Some(reuse_window)),
            &variables(),
            &|_| {},
        )
        .await
}

fn statuses(result: &RunResult) -> Vec<StepStatus> {
    result.steps.iter().map(|step| step.status).collect()
}

const SIGN_IN: &str = r#"- { id: s1, intent: Start, tapOn: { selector: { label: "Sign in" } } }"#;
const CONTINUE: &str =
    r#"- { id: s1, intent: Submit, tapOn: { selector: { label: "Continue" } } }"#;
const SETTINGS: &str =
    r#"- { id: s2, intent: Open Settings, tapOn: { selector: { label: "Settings" } } }"#;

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

/// The variables of the fixture's `local` environment, as Engine gives them (D39–D41): what
/// crampet.yaml declares, with the values env/local.env would hold.
fn fixture_variables() -> Variables {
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
    let value = |name: &String| Some((name.clone(), (*file.get(name.as_str())?).to_owned()));
    let values: HashMap<String, String> = declaration.vars.iter().filter_map(value).collect();
    let secrets: HashMap<String, String> = declaration.secrets.iter().filter_map(value).collect();
    Variables::new(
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
    )
}

#[tokio::test(start_paused = true)]
async fn the_fixture_flow_runs_in_its_environment_without_reporting_its_secret() {
    // Given the fixture's flow, its `local` environment and an app that isn't running
    let library = FlowLibrary::from_files(&BTreeMap::from([(
        "auth/sign-in-open-settings.flow.yaml".to_owned(),
        std::fs::read_to_string(fixture_flow()).unwrap(),
    )]))
    .unwrap();
    let selection = library.selecting(&[], &[], Some("local")).unwrap();
    let variables = fixture_variables();
    variables.check(&selection.flows, &library).unwrap();
    let device = Arc::new(FakeDevice::new(journey(), "welcome").app_state(AppState::NotRunning));
    let events = Mutex::new(Vec::new());

    // When running it
    let flow = selection.flows.first().unwrap();
    let result = runner(&device, Vec::new(), Screenshots::Divergence)
        .run(flow, &session(&device), &variables, &|event| {
            events.lock().unwrap().push(event);
        })
        .await;

    // Then every step passes, with a snapshot and no screenshot
    assert_eq!(result.status, RunResultStatus::Passed);
    assert!(result.divergence.is_none());
    assert_eq!(paths(&result), ["s1", "s2", "s3", "s4", "s5", "s6"]);
    assert!(result.steps.iter().all(|step| {
        step.status == StepStatus::Passed
            && step.warnings.is_empty()
            && step.snapshot.is_some()
            && step.screenshot.is_none()
    }));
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

    // Then events say when each step starts and finishes, in order
    let events = events.into_inner().unwrap();
    assert_eq!(events.len(), 12);
    assert!(matches!(&events[0], RunEvent::StepStarted { .. }));
    assert!(
        matches!(&events[1], RunEvent::StepFinished(step) if step.status == StepStatus::Passed)
    );

    // Then nothing reported holds the typed secret
    let password = result.steps[2]
        .snapshot
        .as_ref()
        .and_then(|snapshot| {
            snapshot
                .root
                .children
                .iter()
                .find(|node| node.identifier.as_deref() == Some("signIn.password"))
        })
        .unwrap();
    assert_eq!(
        password.value.as_deref(),
        Some("${secrets.TEST_USER_PASSWORD}")
    );
    assert!(!serde_json::to_string(&result).unwrap().contains(PASSWORD));
    assert!(!format!("{events:?}").contains(PASSWORD));
}

#[tokio::test(start_paused = true)]
async fn a_fallback_match_passes_with_drift() {
    // Given a selector that only its fallback finds
    let flow = flow(&[
        r#"- { id: s1, intent: Start, tapOn: { selector: { id: welcome.start }, fallbacks: [{ label: "Sign in" }] } }"#,
    ]);

    // When running it
    let result = run(&flow, &device("welcome")).await;

    // Then it passes and says which fallback it used
    assert_eq!(result.status, RunResultStatus::Passed);
    assert_eq!(
        result.steps[0].warnings,
        [StepWarning::SelectorDrift { fallback: 0 }]
    );
}

#[tokio::test(start_paused = true)]
async fn a_failing_step_stops_the_run_with_evidence() {
    // Given a second step that expects what isn't there
    let flow = flow(&[
        SIGN_IN,
        r"- { id: s2, intent: Home shows, assertVisible: { selector: { id: home.greeting } }, timeoutMs: 200 }",
        r#"- { id: s3, intent: Never runs, tapOn: { selector: { label: "Continue" } } }"#,
    ]);
    let device = device("welcome");

    // When running it
    let result = run(&flow, &device).await;

    // Then the run fails at s2, with what's needed to see why, and s3 doesn't run
    assert_eq!(result.status, RunResultStatus::Failed);
    assert_eq!(statuses(&result), [StepStatus::Passed, StepStatus::Failed]);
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

#[tokio::test(start_paused = true)]
async fn an_optional_step_that_does_not_show_is_skipped() {
    // Given an optional tap on a tip that isn't there
    let flow = flow(&[
        r#"- { id: s1, intent: Dismiss the tip, tapOn: { selector: { label: "Got it" } }, optional: true, timeoutMs: 100 }"#,
        r#"- { id: s2, intent: Start, tapOn: { selector: { label: "Sign in" } } }"#,
    ]);

    // When running it
    let result = run(&flow, &device("welcome")).await;

    // Then it's skipped with its reason, and the run goes on
    assert_eq!(result.status, RunResultStatus::Passed);
    assert_eq!(statuses(&result), [StepStatus::Skipped, StepStatus::Passed]);
    assert_eq!(
        result.steps[0].error.as_ref().map(|e| e.code),
        Some(Code::TargetNotFound)
    );
}

fn answered_rating() -> StepWarning {
    StepWarning::Interruption {
        alert: rating(),
        pressed: "Later".to_owned(),
    }
}

#[tokio::test(start_paused = true)]
async fn a_known_interruption_is_answered_by_the_step_that_brought_it_up() {
    // Given a rating prompt the project lists, shown on the home screen
    let device = Arc::new(FakeDevice::new(journey(), "signIn").prompts(&[("home", rating())]));

    // When running past it
    let result = run(&flow(&[CONTINUE, SETTINGS]), &device).await;

    // Then the tap that left sign-in answers it
    assert_eq!(result.status, RunResultStatus::Passed);
    let warnings: Vec<Vec<StepWarning>> = result.steps.iter().map(|s| s.warnings.clone()).collect();
    assert_eq!(warnings, [vec![answered_rating()], vec![]]);
    assert!(
        device
            .log()
            .contains(&r#"answer "Enjoying the app?" with tapButton("Later")"#.to_owned())
    );
    assert_eq!(device.screen(), "settings");
}

/// A sign-in screen that leads to a prompt the system can be kept from showing.
fn save_password_device() -> Arc<FakeDevice> {
    let alert = DeviceAlert {
        title: Some("Save Password?".to_owned()),
        message: None,
        buttons: vec!["Not Now".to_owned(), "Save".to_owned()],
    };
    Arc::new(FakeDevice::new(journey(), "signIn").preventable(&[("home", alert)]))
}

const SHOW_PROMPTS: &str = "preconditions: { systemPrompts: show }";

#[tokio::test(start_paused = true)]
async fn system_prompts_are_prevented_by_default() {
    // Given an app that would ask to save the password
    let device = save_password_device();

    // When running a flow that says nothing about prompts
    let result = run(&flow(&[CONTINUE, SETTINGS]), &device).await;

    // Then no prompt shows
    assert_eq!(result.status, RunResultStatus::Passed);
    assert!(result.steps.iter().all(|step| step.warnings.is_empty()));
    assert_eq!(device.log()[0], "prevent system prompts");
}

#[tokio::test(start_paused = true)]
async fn a_shown_system_prompt_is_in_the_way_without_a_step_for_it() {
    // Given a flow that shows system prompts
    let flow = flow_with("t", Some(SHOW_PROMPTS), &[CONTINUE, SETTINGS]);

    // When running it
    let result = run(&flow, &save_password_device()).await;

    // Then the prompt stops it
    assert!(error_message(&result).contains("Save Password?"));
}

#[tokio::test(start_paused = true)]
async fn a_shown_system_prompt_is_the_flows_to_answer() {
    // Given a step that dismisses it
    let third = SETTINGS.replacen("s2", "s3", 1);
    let flow = flow_with(
        "t",
        Some(SHOW_PROMPTS),
        &[
            CONTINUE,
            "- { id: s2, intent: Keep it unsaved, handleAlert: { action: dismiss } }",
            &third,
        ],
    );
    let device = save_password_device();

    // When running it
    let result = run(&flow, &device).await;

    // Then it passes, having answered
    assert_eq!(result.status, RunResultStatus::Passed);
    assert_eq!(device.log()[0], "show system prompts");
    assert!(
        device
            .log()
            .contains(&r#"answer "Save Password?" with dismiss"#.to_owned())
    );
}

#[tokio::test(start_paused = true)]
async fn a_called_flow_keeps_its_callers_system_prompts_unless_it_says() {
    // Given a flow that shows prompts, calling one that says nothing and one that shows them
    let silent = flow_with("silent", None, &[SIGN_IN]);
    let showing = flow_with(
        "showing",
        Some(SHOW_PROMPTS),
        &[
            r#"- { id: s1, intent: Email, inputText: { selector: { id: signIn.email }, text: "a" } }"#,
        ],
    );
    let flow = flow_with(
        "t",
        Some(SHOW_PROMPTS),
        &[
            "- { id: s1, intent: Call silent, runFlow: { ref: silent } }",
            "- { id: s2, intent: Call showing, runFlow: { ref: showing } }",
        ],
    );
    let device = device("welcome");

    // When running it
    let result = run_with(&flow, &device, vec![silent, showing]).await;

    // Then `silent` doesn't switch them back off
    assert_eq!(result.status, RunResultStatus::Passed);
    let prompts: Vec<String> = device
        .log()
        .into_iter()
        .filter(|line| line.ends_with("system prompts"))
        .collect();
    assert_eq!(prompts, ["show system prompts", "show system prompts"]);
}

#[tokio::test(start_paused = true)]
async fn a_tap_a_prompt_swallowed_is_done_again() {
    // Given a tab whose first tap brings up the prompt instead
    let mut screens = journey();
    screens.get_mut("home").unwrap()[1].prompt = Some(rating());
    let device = Arc::new(FakeDevice::new(screens, "home"));
    let flow = flow(&[
        r#"- { id: s1, intent: Open Settings, tapOn: { selector: { role: tab, label: "Settings" } } }"#,
    ]);

    // When running it
    let result = run(&flow, &device).await;

    // Then the prompt is answered and the tap repeated
    assert_eq!(result.status, RunResultStatus::Passed);
    assert_eq!(result.steps[0].warnings, [answered_rating()]);
    let taps = device.log().iter().filter(|l| l.starts_with("tap")).count();
    assert_eq!(taps, 2);
    assert_eq!(device.screen(), "settings");
}

fn prefixes(lines: &[String], length: usize) -> Vec<String> {
    lines
        .iter()
        .map(|line| line.chars().take(length).collect())
        .collect()
}

#[tokio::test(start_paused = true)]
async fn a_refused_tap_is_retried_within_the_timeout() {
    // Given a button the driver refuses once as covered
    let mut screens = journey();
    screens.get_mut("welcome").unwrap()[0].refuses_once = true;
    let device = Arc::new(FakeDevice::new(screens, "welcome"));

    // When tapping it
    let result = run(&flow(&[SIGN_IN]), &device).await;

    // Then the second try gets through
    assert_eq!(result.status, RunResultStatus::Passed);
    assert_eq!(prefixes(&device.log()[1..], 6), ["refuse", "tap id"]);
    assert_eq!(device.screen(), "signIn");
}

#[tokio::test(start_paused = true)]
async fn a_refused_tap_on_a_reused_screen_is_found_again_on_a_new_one() {
    // Given a refusal on the second step, whose screen is the one the first tap ended on
    let mut screens = journey();
    screens.get_mut("signIn").unwrap()[2].refuses_once = true;
    let device = Arc::new(FakeDevice::new(screens, "welcome"));
    let flow = flow(&[
        SIGN_IN,
        r#"- { id: s2, intent: Submit, tapOn: { selector: { label: "Continue" } } }"#,
    ]);

    // When running it
    let result = run_reusing(&flow, &device, Duration::from_secs(60)).await;

    // Then the tap is retried
    assert_eq!(result.status, RunResultStatus::Passed);
    let log = device.log();
    assert_eq!(prefixes(&log[log.len() - 2..], 6), ["refuse", "tap ty"]);
    assert_eq!(device.screen(), "home");
}

#[tokio::test(start_paused = true)]
async fn the_screen_an_action_ended_on_stands_for_a_presence_but_never_an_absence() {
    for (name, second, saved) in [
        (
            "a presence is found on the settled screen",
            r#"- { id: s2, intent: Form, assertVisible: { selector: { label: "Continue" } } }"#,
            1,
        ),
        (
            "only a new snapshot can say it's gone",
            r#"- { id: s2, intent: Left, assertNotVisible: { selector: { label: "Sign in" } } }"#,
            0,
        ),
    ] {
        // Given the same flow with and without snapshot reuse
        let flow = flow(&[SIGN_IN, second]);
        let mut asked = Vec::new();
        for reuse_window in [Duration::ZERO, Duration::from_secs(60)] {
            let device = device("welcome");

            // When running it
            let result = run_reusing(&flow, &device, reuse_window).await;

            assert_eq!(result.status, RunResultStatus::Passed, "{name}");
            asked.push(device.snapshots());
        }

        // Then reuse saves that many snapshots
        assert_eq!(asked[0] - asked[1], saved, "{name}");
    }
}

/// The journey with a title on the sign-in screen and its Continue button (at y 280 once still)
/// sliding into place over `snapshots` snapshots, 10 points each.
fn moving_button_device(snapshots: usize) -> Arc<FakeDevice> {
    let mut screens = journey();
    let sign_in = screens.get_mut("signIn").unwrap();
    sign_in.insert(
        0,
        FakeElement::text("Enter your details", Some("signIn.title")),
    );
    sign_in[3].moves_until_snapshot = snapshots;
    Arc::new(FakeDevice::new(screens, "welcome"))
}

#[tokio::test(start_paused = true)]
async fn a_moving_target_is_tapped_where_it_came_to_rest() {
    // Given a button still sliding for five snapshots
    let device = moving_button_device(5);
    let flow = flow(&[
        SIGN_IN,
        r#"- { id: s2, intent: Submit, tapOn: { selector: { label: "Continue" } } }"#,
    ]);

    // When running it
    let result = run(&flow, &device).await;

    // Then the tap used the frame two snapshots in a row agreed on
    assert_eq!(result.status, RunResultStatus::Passed);
    assert_eq!(device.tapped_frames().last().map(|f| f.y), Some(330.0));
    assert_eq!(device.screen(), "home");
}

#[tokio::test(start_paused = true)]
async fn a_step_after_an_action_waits_for_the_screen_to_hold_still() {
    for (name, second) in [
        // An element of the outgoing screen could match too.
        (
            "assertion",
            r#"assertVisible: { selector: { label: "Continue" } }"#,
        ),
        (
            "scroll",
            r#"scrollUntilVisible: { selector: { label: "Continue" } }"#,
        ),
    ] {
        // Given a screen still moving after the tap
        let device = moving_button_device(5);
        let second = format!("- {{ id: s2, intent: Form, {second} }}");

        // When running the next step
        let result = run(&flow(&[SIGN_IN, &second]), &device).await;

        // Then it looked until the button was at rest (from the fifth snapshot)
        assert_eq!(result.status, RunResultStatus::Passed, "{name}");
        assert!(device.snapshots() >= 6, "{name}");
    }
}

#[tokio::test(start_paused = true)]
async fn a_target_that_never_holds_still_fails_the_step_without_being_tapped() {
    for (name, second) in [
        ("tap", r#"tapOn: { selector: { label: "Continue" } }"#),
        (
            "assertion",
            r#"assertVisible: { selector: { label: "Continue" } }"#,
        ),
    ] {
        // Given a button that keeps moving
        let device = moving_button_device(usize::MAX);
        let second = format!("- {{ id: s2, intent: Submit, {second}, timeoutMs: 300 }}");

        // When running the step on it
        let result = run(&flow(&[SIGN_IN, &second]), &device).await;

        // Then the step fails, and only the first tap happened
        assert_eq!(result.status, RunResultStatus::Failed, "{name}");
        assert_eq!(error_code(&result), Some(Code::TargetNotFound), "{name}");
        assert_eq!(device.tapped_frames().len(), 1, "{name}");
        assert_eq!(device.screen(), "signIn", "{name}");
    }
}

#[tokio::test(start_paused = true)]
async fn a_screen_committed_settled_is_enough_to_act_on() {
    // Given a still moving button, after a text check that polled the screen
    let device = moving_button_device(50);
    let flow = flow(&[
        SIGN_IN,
        r#"- { id: s2, intent: Title, assertText: { selector: { id: signIn.title }, contains: "details" } }"#,
        r#"- { id: s3, intent: Submit, tapOn: { selector: { label: "Continue" } } }"#,
    ]);

    // When running it
    let result = run_reusing(&flow, &device, Duration::from_secs(60)).await;

    // Then the tap uses that snapshot's frame without a second sighting: snapshot 1 is s1's
    // find, 2 its tap's first change, 3 and 4 s2's, so 280 + 4 × 10.
    assert_eq!(result.status, RunResultStatus::Passed);
    assert_eq!(device.tapped_frames().last().map(|f| f.y), Some(320.0));
}

#[tokio::test(start_paused = true)]
async fn an_assertion_after_an_action_holds_on_two_snapshots_in_a_row() {
    // Snapshot 1 is s1's find, 2 its tap's first change; the third alone would pass s2.
    let mut banner = FakeElement::text("Out of stock", Some("home.outOfStock"));
    banner.appears_at_snapshot = 4;
    let mut old = FakeElement::text("10", Some("home.total"));
    old.gone_at_snapshot = 4;
    let mut new = FakeElement::text("12", Some("home.total"));
    new.appears_at_snapshot = 4;
    for (name, arriving, second) in [
        (
            "an absence the next screen breaks",
            vec![banner],
            r"assertNotVisible: { selector: { id: home.outOfStock } }",
        ),
        (
            "a text of the outgoing screen",
            vec![old, new],
            r#"assertText: { selector: { id: home.total }, equals: "10" }"#,
        ),
    ] {
        // Given a home screen that changes at the fourth snapshot
        let mut screens = journey();
        screens.get_mut("home").unwrap().extend(arriving);
        let device = Arc::new(FakeDevice::new(screens, "signIn"));
        let second = format!("- {{ id: s2, intent: Check, {second}, timeoutMs: 300 }}");

        // When asserting right after the tap
        let result = run(&flow(&[CONTINUE, &second]), &device).await;

        // Then the passing glimpse isn't enough
        assert_eq!(result.status, RunResultStatus::Failed, "{name}");
        assert_eq!(error_code(&result), Some(Code::AssertionFailed), "{name}");
    }
}

#[tokio::test(start_paused = true)]
async fn an_absence_passes_with_a_timeout_shorter_than_a_snapshot() {
    // Given snapshots that take longer than the step's timeout
    let flow = flow(&[
        SIGN_IN,
        r#"- { id: s2, intent: Left, assertNotVisible: { selector: { label: "Sign in" } }, timeoutMs: 30 }"#,
    ]);
    let device =
        Arc::new(FakeDevice::new(journey(), "welcome").snapshot_takes(Duration::from_millis(50)));

    // When running it
    let result = run(&flow, &device).await;

    // Then it still gets its two looks
    assert_eq!(result.status, RunResultStatus::Passed);
}

const SUBMIT_WITH_FALLBACK: &str = r#"- { id: s2, intent: Submit, tapOn: { selector: { id: signIn.submit }, fallbacks: [{ label: "Continue" }] } }"#;

/// A Submit button that shows from the third snapshot.
fn late_submit() -> FakeElement {
    let mut submit = FakeElement::button("Submit", Some("signIn.submit"), Some("home"));
    submit.appears_at_snapshot = 3;
    submit
}

#[tokio::test(start_paused = true)]
async fn drift_is_recorded_only_from_the_match_acted_on() {
    // Given only the fallback on the tap's first change, then the selected button
    let mut screens = journey();
    screens.get_mut("signIn").unwrap().push(late_submit());
    let device = Arc::new(FakeDevice::new(screens, "welcome"));

    // When running it
    let result = run(&flow(&[SIGN_IN, SUBMIT_WITH_FALLBACK]), &device).await;

    // Then Submit (below Continue) is tapped, without drift
    assert_eq!(result.status, RunResultStatus::Passed);
    assert_eq!(result.steps.last().unwrap().warnings, []);
    assert_eq!(device.tapped_frames().last().map(|f| f.y), Some(280.0));
}

#[tokio::test(start_paused = true)]
async fn another_element_in_the_same_spot_does_not_confirm_a_target() {
    // Given the outgoing Continue (the fallback) where Submit shows next, in the same frame
    let mut screens = journey();
    let sign_in = screens.get_mut("signIn").unwrap();
    sign_in[2].gone_at_snapshot = 3;
    sign_in.push(late_submit());
    let device = Arc::new(FakeDevice::new(screens, "welcome"));

    // When running it
    let result = run(&flow(&[SIGN_IN, SUBMIT_WITH_FALLBACK]), &device).await;

    // Then Submit needs its own second sighting: 1 is s1's find, 2 its tap's change, 3 and 4
    // s2's find, 5 its tap's change.
    assert_eq!(result.status, RunResultStatus::Passed);
    assert_eq!(device.snapshots(), 5);
}

#[tokio::test(start_paused = true)]
async fn an_unknown_prompt_fails_the_waiting_step() {
    // Given a prompt the project doesn't list
    let paste = DeviceAlert {
        title: Some("“App” would like to paste".to_owned()),
        message: None,
        buttons: vec!["Don’t Allow".to_owned(), "Allow".to_owned()],
    };
    let device = Arc::new(FakeDevice::new(journey(), "signIn").prompts(&[("home", paste)]));

    // When running past it
    let result = run(&flow(&[CONTINUE, SETTINGS]), &device).await;

    // Then the step fails naming it, and nothing is pressed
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

#[tokio::test(start_paused = true)]
async fn a_called_flow_runs_its_preconditions_with_the_callers_vars() {
    // Given a called flow with preconditions and a variable the caller sets
    let sign_in = flow_with(
        "auth.sign-in",
        Some("preconditions:\n  launchApp: { clearState: true }\n  permissions: { photos: allow }"),
        &[
            SIGN_IN,
            r#"- { id: s2, intent: Email, inputText: { selector: { id: signIn.email }, text: "${vars.EMAIL}" } }"#,
        ],
    );
    let flow = flow(&[
        r#"- { id: s1, intent: Be on sign-in, runFlow: { ref: auth.sign-in, vars: { EMAIL: "x+${run.id}@example.com" } } }"#,
        r#"- { id: s2, intent: Append, inputText: { text: "!", mode: append } }"#,
    ]);
    let device = device("home");

    // When running the caller
    let result = run_with(&flow, &device, vec![sign_in]).await;

    // Then the called steps are nested under the call, after its preconditions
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

#[tokio::test(start_paused = true)]
async fn flows_that_call_each_other_end_in_an_error() {
    // Given two flows that call each other
    let call = |id, other| {
        let step = format!("- {{ id: s1, intent: Call, runFlow: {{ ref: {other} }} }}");
        flow_with(id, None, &[&step])
    };
    let (a, b) = (call("loop.a", "loop.b"), call("loop.b", "loop.a"));

    // When running one
    let result = run_with(&a, &device("welcome"), vec![a.clone(), b]).await;

    // Then the cycle is named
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

#[tokio::test(start_paused = true)]
async fn an_assertion_passes_or_fails_by_what_the_screen_shows() {
    for (name, step, failure) in [
        (
            "text contained",
            r#"assertText: { selector: { id: home.greeting }, contains: "back" }"#,
            None,
        ),
        (
            "text differs",
            r#"assertText: { selector: { id: home.greeting }, equals: "Welcome" }"#,
            Some(r#"shows "Welcome back", not "Welcome""#),
        ),
        (
            "absent",
            r#"assertNotVisible: { selector: { label: "Sign in" } }"#,
            None,
        ),
        (
            "still there",
            r#"assertNotVisible: { selector: { label: "Pay" } }"#,
            Some(""),
        ),
    ] {
        // Given the home screen
        let step = format!("- {{ id: s1, intent: Check, {step}, timeoutMs: 100 }}");

        // When asserting
        let result = run(&flow(&[&step]), &device("home")).await;

        // Then only a wrong claim fails the assertion
        assert_eq!(
            error_code(&result),
            failure.map(|_| Code::AssertionFailed),
            "{name}"
        );
        assert!(
            error_message(&result).contains(failure.unwrap_or("")),
            "{name}"
        );
    }
}

fn scroll_to(text: &str) -> Flow {
    flow(&[&format!(
        r#"- {{ id: s1, intent: Find it, scrollUntilVisible: {{ selector: {{ text: "{text}" }} }} }}"#
    )])
}

#[tokio::test(start_paused = true)]
async fn scroll_until_visible_scrolls_to_the_target() {
    // Given 20 rows, only the first of them on screen
    let device = device("pay");

    // When scrolling to row 18
    let result = run(&scroll_to("Row 18"), &device).await;

    // Then two swipes show it: rows of 60 points from y 100, 800 points of screen, 280 a swipe
    assert_eq!(result.status, RunResultStatus::Passed);
    assert_eq!(
        device.log().iter().filter(|line| *line == "swipe").count(),
        2
    );
}

#[tokio::test(start_paused = true)]
async fn scroll_until_visible_fails_at_the_end_of_the_list() {
    for (name, target, code, message) in [
        (
            "no such row",
            "Row 99",
            Code::TargetNotFound,
            "reached the end",
        ),
        (
            "two such rows",
            "Row 20",
            Code::AmbiguousSelector,
            "2 elements on screen match",
        ),
    ] {
        // Given a list with row 20 twice
        let mut screens = journey();
        screens
            .get_mut("pay")
            .unwrap()
            .push(FakeElement::row("Row 20"));
        let device = Arc::new(FakeDevice::new(screens, "pay"));

        // When scrolling to it
        let result = run(&scroll_to(target), &device).await;

        // Then the end says why
        assert_eq!(error_code(&result), Some(code), "{name}");
        assert!(error_message(&result).contains(message), "{name}");
    }
}

#[tokio::test(start_paused = true)]
async fn scroll_until_visible_waits_out_a_list_that_grows_late_at_its_end() {
    // Given a row that loads 1.5 s after the swipe that moved nothing (about snapshot 7; each
    // snapshot and poll take 150 ms)
    let mut screens = journey();
    let mut late = FakeElement::row("Row 21");
    late.appears_at_snapshot = 17;
    screens.get_mut("pay").unwrap().push(late);
    let device =
        Arc::new(FakeDevice::new(screens, "pay").snapshot_takes(Duration::from_millis(50)));
    let driver: Arc<dyn UiDriver> = device.clone();
    let session = DeviceSession::with_timing(APP, driver, SessionTiming::default());

    // When scrolling to it
    let result = runner(&device, Vec::new(), Screenshots::Divergence)
        .run(&scroll_to("Row 21"), &session, &variables(), &|_| {})
        .await;

    // Then it's found
    assert_eq!(result.status, RunResultStatus::Passed);
}

#[tokio::test(start_paused = true)]
async fn a_crash_is_in_the_divergence() {
    // Given a button that crashes the app
    let mut screens = journey();
    screens.get_mut("home").unwrap().push(FakeElement {
        label: Some("Crash".to_owned()),
        crashes: true,
        ..FakeElement::new(Role::Button)
    });
    let device = Arc::new(FakeDevice::new(screens, "home"));
    let flow = flow(&[
        r#"- { id: s1, intent: Crash it, tapOn: { selector: { label: "Crash" } } }"#,
        SETTINGS,
    ]);

    // When running it
    let result = run(&flow, &device).await;

    // Then the tap's own settling finds the app gone, with the crash report
    assert_eq!(result.status, RunResultStatus::Failed);
    let divergence = result.divergence.unwrap();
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

#[tokio::test(start_paused = true)]
async fn a_missing_variable_in_the_preconditions_is_an_error() {
    // Given preconditions with a variable nobody gives
    let flow = flow_with(
        "t",
        Some(r#"preconditions: { launchApp: { arguments: ["-user", "${vars.USER}"] } }"#),
        &[SIGN_IN],
    );

    // When running it
    let result = run(&flow, &device("welcome")).await;

    // Then no step runs
    assert_eq!(result.status, RunResultStatus::Error);
    assert_eq!(result.steps, [] as [crampet_execution::StepResult; 0]);
    let divergence = result.divergence.unwrap();
    assert_eq!(divergence.path, StepPath::PRECONDITIONS);
    assert_eq!(divergence.error.code, Code::InvalidArguments);
}

#[tokio::test(start_paused = true)]
async fn every_step_is_screenshot_when_configured_and_a_tap_that_does_nothing_warns() {
    // Given a Sign out button that goes nowhere
    let flow = flow(&[
        r#"- { id: s1, intent: Sign out, tapOn: { selector: { label: "Sign out" } } }"#,
        "- { id: s2, intent: Hide the keyboard, hideKeyboard: {} }",
    ]);
    let device = device("settings");

    // When running with a screenshot per step
    let result = runner(&device, Vec::new(), Screenshots::EveryStep)
        .run(&flow, &session(&device), &variables(), &|_| {})
        .await;

    // Then each has one, and the tap says it changed nothing
    assert!(result.steps.iter().all(|step| step.screenshot.is_some()));
    assert_eq!(result.steps[0].warnings, [StepWarning::NoEffect]);
}

#[tokio::test(start_paused = true)]
async fn evidence_is_named_in_run_order() {
    // Given a flow that calls another and then fails
    let sign_in = flow_with("auth.sign-in", None, &[SIGN_IN]);
    let flow = flow_with(
        "pay.card",
        None,
        &[
            "- { id: s1, intent: Sign in, runFlow: { ref: auth.sign-in } }",
            r#"- { id: s2, intent: Missing, tapOn: { selector: { label: "Nope" } }, timeoutMs: 100 }"#,
        ],
    );

    // When running it
    let result = run_with(&flow, &device("welcome"), vec![sign_in]).await;

    // Then its files are numbered by step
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
    let expected = [
        EvidenceKind::Step,
        EvidenceKind::Step,
        EvidenceKind::Divergence,
        EvidenceKind::Divergence,
    ];
    assert_eq!(kinds, expected);
}
