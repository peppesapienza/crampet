//! `RunViewStateTests.swift`: the reducer on a few events, for what the recorded log doesn't
//! show: a failing flow, a session that ends in an error, a step that no one started.

mod support;

use std::time::{Duration, SystemTime};

use crampet_engine::session_event::{FlowRecord, LogLevel, StepRecord};
use crampet_engine::{SessionEvent, SessionState};
use crampet_execution::{RunResultStatus, StepPath, StepStatus};
use crampet_primitives::error::Code;
use crampet_primitives::{CrampetError, FlowId};
use crampet_workspace::runs::RunViewState;

use support::{date, entry};

fn flow() -> FlowId {
    FlowId::new("auth.sign-in")
}

fn called() -> FlowId {
    FlowId::new("auth.open-menu")
}

fn state(events: Vec<SessionEvent>) -> RunViewState {
    let mut state = RunViewState::default();
    for (seq, event) in (1u32..).zip(events) {
        state.apply(&entry(u64::from(seq), date(99.0 + f64::from(seq)), event));
    }
    state
}

fn step(path: &str, flow: FlowId, status: StepStatus) -> StepRecord {
    StepRecord {
        path: StepPath::from_raw(path),
        flow_id: flow,
        status,
        duration_ms: 10,
        warnings: Vec::new(),
        error: None,
    }
}

fn changed(state: SessionState) -> SessionEvent {
    SessionEvent::StateChanged { state, error: None }
}

fn started(path: &str, flow: FlowId, intent: &str) -> SessionEvent {
    SessionEvent::RunStepStarted {
        path: StepPath::from_raw(path),
        flow_id: flow,
        intent: intent.to_owned(),
    }
}

#[test]
fn starts_queued_and_empty() {
    let state = RunViewState::default();
    assert_eq!(state.phase(), SessionState::Queued);
    assert_eq!(
        state.flows,
        [] as [crampet_engine::progress::ProgressFlow; 0]
    );
    assert_eq!(state.last_seq, 0);
    assert_eq!(state.duration(), None);
}

#[test]
fn follows_the_state_machine_and_keeps_the_last_number() {
    let state = state(vec![
        changed(SessionState::Queued),
        changed(SessionState::Building),
        changed(SessionState::Executing),
    ]);
    assert_eq!(state.phase(), SessionState::Executing);
    assert_eq!(state.last_seq, 3);
    assert_eq!(state.ended_at, None);
}

#[test]
fn a_terminal_state_ends_the_session_at_its_time() {
    let error = CrampetError::new(Code::Internal, "The build failed");
    let state = state(vec![
        changed(SessionState::Queued),
        SessionEvent::StateChanged {
            state: SessionState::Error,
            error: Some(error.clone()),
        },
    ]);
    assert_eq!(state.phase(), SessionState::Error);
    assert_eq!(state.error, Some(error));
    assert_eq!(state.duration(), Some(Duration::from_secs(1)));
}

#[test]
fn a_step_result_finishes_the_step_it_answers() {
    let state = state(vec![
        SessionEvent::RunFlowStarted { flow_id: flow() },
        started("s1", flow(), "Open the app"),
        started("s2", flow(), "Tap Sign in"),
        SessionEvent::RunStepResult {
            step: step("s1", flow(), StepStatus::Passed),
        },
    ]);
    let steps = &state.flows[0].steps;
    let running: Vec<bool> = steps
        .iter()
        .map(crampet_engine::progress::ProgressStep::is_running)
        .collect();
    assert_eq!(running, [false, true]);
    assert_eq!(
        steps[0].result.as_ref().map(|r| r.status),
        Some(StepStatus::Passed)
    );
    assert!(state.flows[0].is_running());
}

#[test]
fn a_called_flows_steps_stay_with_the_flow_that_called_it() {
    let state = state(vec![
        SessionEvent::RunFlowStarted { flow_id: flow() },
        started("s1", flow(), "Open the menu"),
        started("s1/s1", called(), "Tap Menu"),
        SessionEvent::RunStepResult {
            step: step("s1/s1", called(), StepStatus::Passed),
        },
        SessionEvent::RunStepResult {
            step: step("s1", flow(), StepStatus::Passed),
        },
    ]);
    let ids: Vec<&FlowId> = state.flows.iter().map(|f| &f.id).collect();
    assert_eq!(ids, [&flow()]);
    let owners: Vec<&FlowId> = state.flows[0].steps.iter().map(|s| &s.flow_id).collect();
    assert_eq!(owners, [&flow(), &called()]);
    assert!(state.flows[0].steps.iter().all(|s| !s.is_running()));
}

#[test]
fn counts_flows_by_how_they_ended() {
    let record = |id: FlowId, status| SessionEvent::RunFlowFinished {
        result: FlowRecord {
            flow_id: id,
            status,
            duration_ms: 5,
            stopped_at: None,
            error: None,
            app_state: None,
        },
    };
    let state = state(vec![
        SessionEvent::RunFlowStarted { flow_id: flow() },
        record(flow(), RunResultStatus::Passed),
        SessionEvent::RunFlowStarted { flow_id: called() },
        record(called(), RunResultStatus::Failed),
        SessionEvent::RunFlowStarted {
            flow_id: FlowId::new("settings.open"),
        },
    ]);
    assert_eq!(state.finished_flow_count(), 2);
    assert_eq!(state.passed_flow_count(), 1);
    assert_eq!(state.failed_flow_count(), 1);
    let running: Vec<bool> = state
        .flows
        .iter()
        .map(crampet_engine::progress::ProgressFlow::is_running)
        .collect();
    assert_eq!(running, [false, false, true]);
}

#[test]
fn ignores_results_no_step_and_no_flow_are_waiting_for() {
    let before = state(vec![changed(SessionState::Executing)]);
    let mut after = before.clone();
    after.apply(&entry(2, SystemTime::now(), started("s1", flow(), "")));
    after.apply(&entry(
        3,
        SystemTime::now(),
        SessionEvent::RunStepResult {
            step: step("s1", flow(), StepStatus::Passed),
        },
    ));
    assert_eq!(
        after.flows,
        [] as [crampet_engine::progress::ProgressFlow; 0]
    );
    assert_eq!(after.phase(), SessionState::Executing);
}

#[test]
fn collects_artifacts_and_log_lines() {
    let state = state(vec![
        SessionEvent::ArtifactCreated {
            path: "a.png".to_owned(),
        },
        SessionEvent::Log {
            level: LogLevel::Info,
            message: "Skipped `x`".to_owned(),
        },
        SessionEvent::ArtifactCreated {
            path: "b.png".to_owned(),
        },
    ]);
    assert_eq!(state.artifacts, ["a.png", "b.png"]);
    let messages: Vec<&str> = state.log.iter().map(|l| l.message.as_str()).collect();
    assert_eq!(messages, ["Skipped `x`"]);
}
