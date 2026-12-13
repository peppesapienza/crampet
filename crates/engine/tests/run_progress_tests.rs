use std::fs;
use std::time::{Duration, SystemTime};

use crampet_engine::progress::{RunProgress, Verdict};
use crampet_engine::session_event::{FlowRecord, SkippedFlow, StepRecord};
use crampet_engine::session_event::{SessionEntry, SessionEvent, SessionState};
use crampet_engine::{Engine, RunOutcome};

use crampet_execution::{RunResultStatus, StepPath, StepStatus};
use crampet_primitives::FlowId;

fn path(raw: &str) -> StepPath {
    StepPath::from_raw(raw)
}

fn id(raw: &str) -> FlowId {
    FlowId::new(raw)
}

fn progress(events: Vec<SessionEvent>) -> RunProgress {
    let mut progress = RunProgress::new();
    for (index, event) in events.into_iter().enumerate() {
        progress.apply(&SessionEntry {
            seq: index as u64 + 1,
            at: SystemTime::now(),
            event,
        });
    }
    progress
}

fn step(path: StepPath, flow: &str) -> StepRecord {
    StepRecord {
        path,
        flow_id: id(flow),
        status: StepStatus::Passed,
        duration_ms: 400,
        warnings: Vec::new(),
        error: None,
    }
}

fn result(flow: &str, status: RunResultStatus) -> FlowRecord {
    FlowRecord {
        flow_id: id(flow),
        status,
        duration_ms: 1_000,
        stopped_at: None,
        error: None,
        app_state: None,
    }
}

fn started(path: StepPath, flow: &str, intent: &str) -> SessionEvent {
    SessionEvent::RunStepStarted {
        path,
        flow_id: id(flow),
        intent: intent.to_owned(),
    }
}

fn flow_started(flow: &str) -> SessionEvent {
    SessionEvent::RunFlowStarted { flow_id: id(flow) }
}

fn flow_finished(flow: &str, status: RunResultStatus) -> SessionEvent {
    SessionEvent::RunFlowFinished {
        result: result(flow, status),
    }
}

fn artifact(path: &str) -> SessionEvent {
    SessionEvent::ArtifactCreated {
        path: path.to_owned(),
    }
}

#[test]
fn steps_land_on_the_running_flow_called_flows_included() {
    let progress = progress(vec![
        flow_started("a"),
        started(path("s1"), "a", "Open the sign-in screen"),
        SessionEvent::RunStepResult {
            step: step(path("s1"), "a"),
        },
        started(path("s2"), "a", "Sign in"),
        started(path("s2/s1"), "auth.sign-in", "Enter the email"),
        SessionEvent::RunStepResult {
            step: step(path("s2/s1"), "auth.sign-in"),
        },
    ]);

    let flow = progress.running().expect("a running flow");
    assert_eq!(flow.id, id("a"));
    assert_eq!(
        flow.steps
            .iter()
            .map(|s| s.path.clone())
            .collect::<Vec<_>>(),
        [path("s1"), path("s2"), path("s2/s1")]
    );
    assert_eq!(
        flow.steps
            .iter()
            .map(crampet_engine::progress::ProgressStep::is_running)
            .collect::<Vec<_>>(),
        [false, true, false]
    );
    assert_eq!(flow.intent(&path("s2/s1")), Some("Enter the email"));
}

/// D30: a flow's evidence is its own; what's written outside a flow (the driver's log) is the
/// session's.
#[test]
fn evidence_belongs_to_the_flow_writing_it() {
    let progress = progress(vec![
        artifact("driver.log"),
        flow_started("a"),
        artifact("a/001-s1.snapshot.json"),
        flow_finished("a", RunResultStatus::Failed),
        flow_started("b"),
        artifact("b/001-s1.snapshot.json"),
    ]);

    assert_eq!(progress.artifacts, ["driver.log"]);
    assert_eq!(
        progress
            .flows
            .iter()
            .map(|f| f.artifacts.clone())
            .collect::<Vec<_>>(),
        [["a/001-s1.snapshot.json"], ["b/001-s1.snapshot.json"]]
    );
}

#[test]
fn a_finished_run_has_its_verdict_and_duration() {
    let start = SystemTime::UNIX_EPOCH + Duration::from_hours(271_752);
    let mut progress = RunProgress::new();
    let events = vec![
        SessionEvent::state_changed(SessionState::Executing),
        flow_started("a"),
        flow_finished("a", RunResultStatus::Passed),
        flow_started("b"),
        flow_finished("b", RunResultStatus::Error),
        SessionEvent::state_changed(SessionState::Completed),
    ];
    for (index, event) in events.into_iter().enumerate() {
        progress.apply(&SessionEntry {
            seq: index as u64 + 1,
            at: start + Duration::from_secs(index as u64),
            event,
        });
    }

    assert!(progress.running().is_none());
    assert_eq!(progress.count(RunResultStatus::Passed), 1);
    assert_eq!(progress.count(RunResultStatus::Error), 1);
    assert_eq!(progress.outcome(), RunOutcome::Error);
    assert_eq!(progress.duration(), Some(Duration::from_secs(5)));
    assert_eq!(progress.last_seq, 6);
}

/// A result for a flow that isn't the running one (a log cut short, then resumed) is dropped,
/// not pinned on the wrong flow.
#[test]
fn a_result_for_another_flow_is_dropped() {
    let progress = progress(vec![
        flow_started("a"),
        flow_finished("b", RunResultStatus::Passed),
    ]);
    assert_eq!(progress.running().map(|f| f.id.clone()), Some(id("a")));
}

#[test]
fn each_selected_flow_then_each_skipped_has_a_verdict() {
    let skipped = SkippedFlow {
        flow_id: id("d"),
        restricted_by: id("auth.login"),
        environments: vec!["staging".to_owned()],
    };
    let progress = progress(vec![
        SessionEvent::state_changed(SessionState::Queued),
        SessionEvent::RunSelected {
            flows: vec![id("a"), id("b"), id("c")],
            skipped: vec![skipped],
        },
        flow_started("a"),
        flow_finished("a", RunResultStatus::Failed),
        flow_started("b"),
        started(path("s1"), "b", "Open the screen"),
        SessionEvent::state_changed(SessionState::Cancelled),
    ]);

    assert_eq!(progress.selected, Some(vec![id("a"), id("b"), id("c")]));
    let verdicts = progress.verdicts();
    assert_eq!(
        verdicts
            .iter()
            .map(|v| v.flow_id().clone())
            .collect::<Vec<_>>(),
        [id("a"), id("b"), id("c"), id("d")]
    );
    let [
        Verdict::Finished(_, result),
        Verdict::Stopped(stopped),
        Verdict::NotRun(_),
        Verdict::Skipped(restriction),
    ] = verdicts.as_slice()
    else {
        panic!("{verdicts:?}");
    };
    assert_eq!(result.status, RunResultStatus::Failed);
    assert_eq!(
        stopped.steps.last().map(|s| s.path.clone()),
        Some(path("s1"))
    );
    assert_eq!(
        restriction.to_string(),
        "it calls `auth.login`, which runs only in `staging`"
    );
}

/// A log written before `runSelected` still folds: its selection is the flows that started.
#[test]
fn a_log_without_its_selection_has_a_verdict_per_started_flow() {
    let progress = progress(vec![
        flow_started("a"),
        flow_finished("a", RunResultStatus::Passed),
        flow_started("b"),
        SessionEvent::StateChanged {
            state: SessionState::Error,
            error: None,
        },
    ]);

    assert_eq!(progress.selected, None);
    assert_eq!(
        progress
            .verdicts()
            .iter()
            .map(|v| v.flow_id().clone())
            .collect::<Vec<_>>(),
        [id("a"), id("b")]
    );
}

#[test]
fn recorded_events_read_a_session_folder() {
    let folder = std::env::temp_dir().join(format!("RunProgressTests-{}", uuid::Uuid::new_v4()));
    fs::create_dir_all(&folder).unwrap();
    let log = "{\"seq\":1,\"at\":\"2026-10-17T10:23:02Z\",\"event\":{\"stateChanged\":{\"state\":\"queued\"}}}\n\
               {\"seq\":2,\"at\":\"2026-10-17T10:23:03Z\",\"event\":{\"stateChanged\":{\"state\":\"building\"}}}\n";
    fs::write(folder.join("events.ndjson"), log).unwrap();

    let seqs = |from| {
        Engine::recorded_events(&folder, from)
            .unwrap()
            .iter()
            .map(|e| e.seq)
            .collect::<Vec<_>>()
    };
    assert_eq!(seqs(1), [1, 2]);
    assert_eq!(seqs(2), [2]);
    fs::remove_dir_all(&folder).unwrap();
}
