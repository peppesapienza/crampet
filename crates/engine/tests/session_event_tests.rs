//! What a run session writes to `events.ndjson`, through
//! persistence's `EventLog` (D42, D43, D46); and the recorded sessions of
//! `fixtures/recordings/sessions`, which must read and write back byte for byte (13 §2).

use std::fs;
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime};

use crampet_device::{AppState, DeviceAlert, DeviceLocale, OsVersion};
use crampet_engine::session_event::authoring::{
    AuthoringState, PlanQuestion, PlanRecord, TraceAction, TraceOutcome,
};
use crampet_engine::session_event::{FlowRecord, FlowText, LogLevel, SkippedFlow, StepRecord};
use crampet_engine::session_event::{SessionEntry, SessionEvent, SessionState};

use crampet_execution::{
    Divergence, HealMode, Revision, RunResult, RunResultStatus, RunSetup, StepPath, StepResult,
    StepStatus, StepWarning, Trigger, evidence_folder,
};
use crampet_persistence::{EventLog, LoggedEvent};
use crampet_primitives::error::Code;
use crampet_primitives::{CrampetError, FlowId, Platform, ProjectId, RunId, SecretRedaction};

type Log = EventLog<SessionEvent>;

const PASSWORD: &str = "correct horse battery staple";
const PROJECT: &str = "3F2504E0-4F89-41D3-9A0C-0305E82C3301";

/// `Date(timeIntervalSinceReferenceDate: 813_661_920)`: 2026-10-14T09:12:00Z.
fn start() -> SystemTime {
    SystemTime::UNIX_EPOCH + Duration::from_mins(29_866_152)
}

fn folder() -> PathBuf {
    let folder = std::env::temp_dir().join(format!("SessionEventTests-{}", uuid::Uuid::new_v4()));
    fs::create_dir_all(&folder).unwrap();
    folder
}

fn id(raw: &str) -> FlowId {
    FlowId::new(raw)
}

fn path(raw: &str) -> StepPath {
    StepPath::from_raw(raw)
}

fn failure() -> CrampetError {
    CrampetError::new(Code::AssertionFailed, "`home.greeting` shows `Hi qa`")
        .with_hint("Check the greeting")
}

fn setup() -> RunSetup {
    RunSetup {
        platform: Platform::Ios,
        device_name: "iPhone 17".to_owned(),
        os_name: "iOS".to_owned(),
        os_version: OsVersion::new(vec![27, 0]),
        locale: DeviceLocale::standard(),
        services_off: std::collections::BTreeSet::new(),
        build: Some("b7e1".to_owned()),
        revision: Some(Revision {
            commit: "8c0b474".to_owned(),
            is_dirty: true,
        }),
        trigger: Trigger::Cli,
        environment: Some("staging".to_owned()),
        heal_mode: HealMode::Off,
    }
}

fn state(state: SessionState) -> SessionEvent {
    SessionEvent::state_changed(state)
}

/// One run of a flow that calls another, as #13 writes it.
fn run() -> Vec<SessionEvent> {
    vec![
        state(SessionState::Queued),
        state(SessionState::Executing),
        SessionEvent::RunStarted {
            run_id: RunId::parse("6E1C3F4A-2B5D-4C7E-8F90-A1B2C3D4E5F6").unwrap(),
            project_id: ProjectId::new(PROJECT),
            setup: setup(),
            flows: vec![
                FlowText {
                    id: id("auth.sign-in"),
                    text: "crampet: 0\nid: auth.sign-in\n…".to_owned(),
                },
                FlowText {
                    id: id("home.open"),
                    text: "crampet: 0\nid: home.open\n…".to_owned(),
                },
            ],
        },
        SessionEvent::RunFlowStarted {
            flow_id: id("home.open"),
        },
        SessionEvent::RunStepStarted {
            path: path("s1/s3"),
            flow_id: id("auth.sign-in"),
            intent: "Sign in".to_owned(),
        },
        SessionEvent::RunStepResult {
            step: StepRecord {
                path: path("s1/s3"),
                flow_id: id("auth.sign-in"),
                status: StepStatus::Passed,
                duration_ms: 812,
                warnings: vec![
                    StepWarning::SelectorDrift { fallback: 1 },
                    StepWarning::NoEffect,
                    StepWarning::Interruption {
                        alert: DeviceAlert {
                            title: Some("Allow?".to_owned()),
                            message: None,
                            buttons: vec!["Allow".to_owned()],
                        },
                        pressed: "Allow".to_owned(),
                    },
                ],
                error: None,
            },
        },
        SessionEvent::ArtifactCreated {
            path: "home.open/001-s1~s3.snapshot.json".to_owned(),
        },
        SessionEvent::RunStepResult {
            step: StepRecord {
                path: path("s2"),
                flow_id: id("home.open"),
                status: StepStatus::Failed,
                duration_ms: 10_004,
                warnings: vec![],
                error: Some(failure()),
            },
        },
        SessionEvent::RunFlowFinished {
            result: FlowRecord {
                flow_id: id("home.open"),
                status: RunResultStatus::Failed,
                duration_ms: 10_816,
                stopped_at: Some(path("s2")),
                error: Some(failure()),
                app_state: Some(AppState::Foreground),
            },
        },
        SessionEvent::Log {
            level: LogLevel::Info,
            message: "1 flow failed".to_owned(),
        },
        state(SessionState::Completed),
    ]
}

fn events(entries: &[SessionEntry]) -> Vec<SessionEvent> {
    entries.iter().map(|entry| entry.event.clone()).collect()
}

#[test]
fn a_run_reads_back_as_it_was_written() {
    let file = folder().join("events.ndjson");
    let log = Log::open(&file, SecretRedaction::default()).unwrap();
    let mut written = Vec::new();
    for (index, event) in run().iter().enumerate() {
        written.push(
            log.append(event, start() + Duration::from_secs(index as u64))
                .unwrap(),
        );
    }
    log.close().unwrap();

    assert_eq!(events(&written), run());
    assert_eq!(Log::entries(&file, 1).unwrap(), written);
    assert_eq!(events(&Log::entries(&file, 9).unwrap()), run()[8..]);
}

#[test]
fn lines_are_the_documented_format() {
    let file = folder().join("events.ndjson");
    let log = Log::open(&file, SecretRedaction::default()).unwrap();
    for event in run() {
        log.append(&event, start()).unwrap();
    }
    log.close().unwrap();

    let text = fs::read_to_string(&file).unwrap();
    let lines: Vec<&str> = text.lines().collect();
    let at = r#""at":"2026-10-14T09:12:00Z""#;
    assert_eq!(
        lines[1],
        format!(r#"{{"seq":2,{at},"event":{{"stateChanged":{{"state":"executing"}}}}}}"#)
    );
    assert_eq!(
        lines[3],
        format!(r#"{{"seq":4,{at},"event":{{"runFlowStarted":{{"flowID":"home.open"}}}}}}"#)
    );
    assert_eq!(
        lines[7],
        format!(
            r#"{{"seq":8,{at},"event":{{"runStepResult":{{"step":{{"durationMs":10004,"error":{{"code":"ASSERTION_FAILED","hint":"Check the greeting","message":"`home.greeting` shows `Hi qa`"}},"flowID":"home.open","path":"s2","status":"failed","warnings":[]}}}}}}}}"#
        )
    );
    assert!(lines[2].contains(r#""setup":{"build":"b7e1","deviceName":"iPhone 17","#));
    assert!(lines[2].contains(r#""osVersion":"27.0""#));
    assert!(lines[5].contains(r#""path":"s1/s3""#));
}

#[test]
fn a_runs_selection_reads_back_in_the_documented_format() {
    let file = folder().join("events.ndjson");
    let log = Log::open(&file, SecretRedaction::default()).unwrap();
    let selected = SessionEvent::RunSelected {
        flows: vec![id("home.open")],
        skipped: vec![SkippedFlow {
            flow_id: id("billing.pay"),
            restricted_by: id("auth.sign-in"),
            environments: vec!["staging".to_owned()],
        }],
    };
    log.append(&selected, start()).unwrap();
    log.close().unwrap();

    assert_eq!(
        fs::read_to_string(&file).unwrap(),
        concat!(
            r#"{"seq":1,"at":"2026-10-14T09:12:00Z","event":{"runSelected":{"flows":["home.open"],"#,
            r#""skipped":[{"environments":["staging"],"flowID":"billing.pay","#,
            r#""restrictedBy":"auth.sign-in"}]}}}"#,
            "\n"
        )
    );
    assert_eq!(events(&Log::entries(&file, 1).unwrap()), [selected]);
}

#[test]
fn secrets_are_redacted_from_free_text_only() {
    let file = folder().join("events.ndjson");
    let log = Log::open(
        &file,
        SecretRedaction::new([("TEST_USER_PASSWORD", PASSWORD)]),
    )
    .unwrap();
    let leaked = CrampetError::new(Code::AssertionFailed, format!("Field shows `{PASSWORD}`"))
        .with_hint(format!("Not `{PASSWORD}`"));
    let events = vec![
        SessionEvent::StateChanged {
            state: SessionState::Error,
            error: Some(leaked.clone()),
        },
        SessionEvent::RunStepResult {
            step: StepRecord {
                path: path("s3"),
                flow_id: id("auth.sign-in"),
                status: StepStatus::Failed,
                duration_ms: 1,
                warnings: vec![StepWarning::Interruption {
                    alert: DeviceAlert {
                        title: Some(format!("Save {PASSWORD}?")),
                        message: Some(PASSWORD.to_owned()),
                        buttons: vec!["Not Now".to_owned()],
                    },
                    pressed: "Not Now".to_owned(),
                }],
                error: Some(leaked.clone()),
            },
        },
        SessionEvent::RunFlowFinished {
            result: FlowRecord {
                flow_id: id("auth.sign-in"),
                status: RunResultStatus::Failed,
                duration_ms: 1,
                stopped_at: Some(path("s3")),
                error: Some(leaked),
                app_state: None,
            },
        },
        SessionEvent::Log {
            level: LogLevel::Error,
            message: format!("typed {PASSWORD}"),
        },
    ];
    for event in &events {
        log.append(event, SystemTime::now()).unwrap();
    }
    log.close().unwrap();

    let text = fs::read_to_string(&file).unwrap();
    assert!(!text.contains(PASSWORD));
    assert!(text.contains("Field shows `${secrets.TEST_USER_PASSWORD}`"));
    assert!(text.contains("Save ${secrets.TEST_USER_PASSWORD}?"));
    assert!(text.contains("typed ${secrets.TEST_USER_PASSWORD}"));
}

#[test]
fn no_flows_evidence_folder_can_be_the_walks_screens() {
    assert!(!id(SessionEvent::WALK_SCREENS_FOLDER).is_well_formed());
    assert_eq!(SessionEvent::walk_screen(12), "walk~screens/012.jpg");
    // A flow named like the folder's parts keeps its evidence apart.
    assert_ne!(
        evidence_folder(&id("walk"), 1),
        SessionEvent::WALK_SCREENS_FOLDER
    );
}

#[test]
fn ids_paths_and_flow_texts_are_never_redacted() {
    // A short secret (a PIN) can appear inside an id or a flow's text; redacting there would
    // corrupt the id or change the flow's version (D23).
    let run = run();
    let started = &run[2];
    let step = &run[4];

    assert_eq!(
        &started.redacting_secrets(&SecretRedaction::new([("PIN", "3F25")])),
        started
    );
    assert_eq!(
        &step.redacting_secrets(&SecretRedaction::new([("PIN", "s1")])),
        step
    );
}

#[test]
fn steps_and_flows_are_recorded_without_their_evidence() {
    let step = StepResult {
        path: path("s1/s3"),
        flow_id: id("auth.sign-in"),
        status: StepStatus::Failed,
        duration: Duration::from_millis(812) + Duration::from_micros(999),
        warnings: vec![StepWarning::NoEffect],
        error: Some(failure()),
        snapshot: None,
        screenshot: Some(vec![0x89, 0x50]),
    };
    let result = RunResult {
        flow_id: id("home.open"),
        status: RunResultStatus::Failed,
        duration: Duration::from_secs(10) + Duration::from_millis(816),
        steps: vec![step.clone()],
        divergence: Some(Divergence {
            path: path("s1/s3"),
            flow_id: id("auth.sign-in"),
            intent: "Sign in".to_owned(),
            error: failure(),
            snapshot: None,
            screenshot: Some(vec![0x89]),
            app_state: Some(AppState::Foreground),
            crash: None,
        }),
    };

    assert_eq!(
        StepRecord::from(&step),
        StepRecord {
            path: path("s1/s3"),
            flow_id: id("auth.sign-in"),
            status: StepStatus::Failed,
            duration_ms: 812,
            warnings: vec![StepWarning::NoEffect],
            error: Some(failure()),
        }
    );
    assert_eq!(
        FlowRecord::from(&result),
        FlowRecord {
            flow_id: id("home.open"),
            status: RunResultStatus::Failed,
            duration_ms: 10_816,
            stopped_at: Some(path("s1/s3")),
            error: Some(failure()),
            app_state: Some(AppState::Foreground),
        }
    );
    // Whole milliseconds, rounded down, as the index keeps them (D37).
    assert_eq!(
        u128::try_from(StepRecord::from(&step).duration_ms).unwrap(),
        step.duration.as_millis()
    );
}

#[test]
fn a_passing_flow_stopped_nowhere() {
    let passed = RunResult {
        flow_id: id("home.open"),
        status: RunResultStatus::Passed,
        duration: Duration::from_millis(5),
        steps: vec![],
        divergence: None,
    };

    let record = FlowRecord::from(&passed);

    assert_eq!(record.stopped_at, None);
    assert_eq!(record.error, None);
    assert_eq!(record.app_state, None);
}

#[test]
fn only_terminal_states_end_a_session() {
    let states = [
        SessionState::Queued,
        SessionState::Building,
        SessionState::PreparingDevice,
        SessionState::Executing,
        SessionState::Completed,
        SessionState::Error,
        SessionState::Cancelled,
    ];
    assert_eq!(
        states
            .into_iter()
            .filter(|state| state.is_terminal())
            .collect::<Vec<_>>(),
        [
            SessionState::Completed,
            SessionState::Error,
            SessionState::Cancelled
        ]
    );
}

/// An authoring session's events, each kind once, as the pipeline writes them.
fn authoring() -> Vec<SessionEvent> {
    let text = |raw: &str| raw.to_owned();
    vec![
        SessionEvent::AuthoringStarted {
            project_id: ProjectId::new(PROJECT),
            intent: format!("Sign in as {PASSWORD}"),
            flow_id: id("authored.sign-in"),
            environment: Some(text("staging")),
        },
        SessionEvent::AuthoringStateChanged {
            state: AuthoringState::Planning,
            error: None,
        },
        SessionEvent::PlanProposed {
            plan: PlanRecord {
                intents: vec![format!("Type {PASSWORD}")],
                reused_flows: vec![id("auth.welcome")],
                vars: vec![text("EMAIL")],
                secrets: vec![text("PASSWORD")],
                questions: vec![PlanQuestion {
                    text: text("Which user?"),
                    answer: Some(PASSWORD.to_owned()),
                }],
            },
        },
        SessionEvent::PlanRevisionRequested {
            feedback: format!("Not {PASSWORD}"),
        },
        SessionEvent::AgentStarted {
            role: text("operator"),
            model: text("claude-sonnet-5-5"),
        },
        SessionEvent::AgentSaid {
            role: text("operator"),
            text: format!("I typed {PASSWORD}"),
        },
        SessionEvent::AgentSpent {
            role: text("operator"),
            turns: 3,
            cost_usd: 0.02,
        },
        SessionEvent::QuestionAsked {
            question: format!("Delete {PASSWORD}?"),
            confirms: vec![text("Delete")],
        },
        SessionEvent::QuestionAnswered {
            answer: text("Yes"),
            confirmed: vec![text("Delete")],
        },
        SessionEvent::TraceAction {
            action: TraceAction {
                tool: text("fill"),
                target: Some(text("#signIn.email")),
                detail: Some(format!("“{PASSWORD}”")),
                outcome: TraceOutcome::Failed,
                message: Some(format!("No {PASSWORD}")),
            },
        },
        SessionEvent::TraceStepMarked {
            intent: text("Sign in"),
            assertions: Vec::new(),
        },
        SessionEvent::TraceFinished {
            summary: text("Signed in"),
            assertions: vec![text("Home shows")],
        },
        SessionEvent::ExplorationFinished {
            summary: text("Signed in"),
            assertions: vec![text("Home shows")],
        },
        SessionEvent::RecordingRejected {
            feedback: text("Again"),
        },
        SessionEvent::RecordingApproved {},
        SessionEvent::DraftReviewed {
            deterministic: FlowText {
                id: id("authored.sign-in"),
                text: text("crampet: 0\n"),
            },
        },
        SessionEvent::DraftSynthesized {
            attempt: 1,
            flow: FlowText {
                id: id("authored.sign-in"),
                text: text("crampet: 0\n…"),
            },
        },
        SessionEvent::FlowSaved {
            flow_id: id("authored.sign-in"),
            path: text("authored/sign-in.flow.yaml"),
        },
        SessionEvent::AuthoringStateChanged {
            state: AuthoringState::Failed,
            error: Some(failure()),
        },
    ]
}

#[test]
fn an_authoring_session_reads_back_as_it_was_written_without_its_secrets() {
    let file = folder().join("events.ndjson");
    let redaction = SecretRedaction::new([("PASSWORD", PASSWORD)]);
    let log = Log::open(&file, redaction.clone()).unwrap();
    for event in authoring() {
        log.append(&event, SystemTime::now()).unwrap();
    }
    log.close().unwrap();

    let text = fs::read_to_string(&file).unwrap();
    assert!(!text.contains(PASSWORD));
    let read = events(&Log::entries(&file, 1).unwrap());
    assert_eq!(
        read,
        authoring()
            .iter()
            .map(|event| event.redacting_secrets(&redaction))
            .collect::<Vec<_>>()
    );
    let ends: Vec<&SessionEvent> = read.iter().filter(|event| event.is_end()).collect();
    assert_eq!(ends, [read.last().unwrap()]);
    assert!(text.contains(r#"{"recordingApproved":{}}"#));
}

#[test]
fn only_terminal_authoring_states_end_a_session() {
    assert_eq!(
        AuthoringState::ALL
            .into_iter()
            .filter(|state| state.is_terminal())
            .collect::<Vec<_>>(),
        [
            AuthoringState::Done,
            AuthoringState::Failed,
            AuthoringState::Cancelled
        ]
    );
    assert_eq!(
        AuthoringState::ALL
            .into_iter()
            .filter(|state| state.awaits_reply())
            .collect::<Vec<_>>(),
        [
            AuthoringState::AwaitingPlanReview,
            AuthoringState::NeedsInput,
            AuthoringState::AwaitingReview,
            AuthoringState::AwaitingSave
        ]
    );
}

fn recorded_sessions() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../fixtures/recordings/sessions")
}

/// 13 §2: every recorded session reads as typed events and writes back to the same bytes, so what
/// the Swift build logged still opens.
#[test]
fn recorded_sessions_round_trip_byte_for_byte() {
    let mut checked = Vec::new();
    for session in fs::read_dir(recorded_sessions()).unwrap() {
        let session = session.unwrap().path();
        let recorded = session.join("events.ndjson");
        if !recorded.exists() {
            continue;
        }
        let entries = Log::entries(&recorded, 1).unwrap();
        let rewritten = folder().join("events.ndjson");
        let log = Log::open(&rewritten, SecretRedaction::default()).unwrap();
        for entry in &entries {
            let written = log.append(&entry.event, entry.at).unwrap();
            assert_eq!(written.seq, entry.seq, "{}", recorded.display());
        }
        log.close().unwrap();
        let expected = fs::read_to_string(&recorded).unwrap();
        let actual = fs::read_to_string(&rewritten).unwrap();
        for (line, (expected, actual)) in expected.lines().zip(actual.lines()).enumerate() {
            assert_eq!(actual, expected, "{} line {}", recorded.display(), line + 1);
        }
        assert_eq!(actual, expected, "{}", recorded.display());
        checked.push(session.file_name().unwrap().to_string_lossy().into_owned());
    }
    checked.sort();
    assert_eq!(
        checked,
        [
            "authored-flow",
            "boot-timeout",
            "cancelled-run",
            "failed-step",
            "fixture-flows",
            "frame-track",
            "heal-needs-human",
            "healed-step",
            "orphaned-run",
            "promoted-fallback"
        ]
    );
}
