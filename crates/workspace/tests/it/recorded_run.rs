//! The reducer and the model on what Engine really logged (D61).
//! `fixture-flows` is `crampet run` of the sample app's six flows, all green; `cancelled-run`
//! the same run cancelled during its first step; and `orphaned-run` a run whose process died
//! mid-step: its log has no end, and the replay gives it the `abandoned` one Engine's stream
//! does (ADR-0016). The logs are read in place from `fixtures/recordings/sessions/`.

use std::collections::HashSet;
use std::time::Duration;

use crampet_engine::RunOutcome;
use crampet_engine::progress::ProgressStep;
use crampet_engine::session_event::{SessionEntry, SessionEvent, SessionState};

use crampet_execution::{RunResultStatus, StepStatus};
use crampet_primitives::{FlowId, SessionId};
use crampet_workspace::runs::RunViewState;
use crampet_workspace::sessions::{Pacing, SessionEvents, SessionReplay};

fn replay(name: &str, session: SessionId) -> SessionReplay {
    SessionReplay::fixture(name, session, Pacing::Immediate)
}

async fn entries(name: &str, seq: u64) -> Vec<SessionEntry> {
    let session = SessionId::new();
    replay(name, session)
        .events(&session, seq)
        .await
        .collect()
        .await
        .unwrap()
}

async fn state(name: &str) -> RunViewState {
    let mut state = RunViewState::default();
    for entry in entries(name, 1).await {
        state.apply(&entry);
    }
    state
}

fn ids(state: &RunViewState) -> Vec<&str> {
    state.flows.iter().map(|f| f.id.as_str()).collect()
}

#[tokio::test]
async fn a_passing_run_ends_completed_with_every_flow_and_step_passed() {
    // Given the log of six green flows
    // When it's reduced
    let state = state("fixture-flows").await;

    // Then the run completed, with every flow and step passed
    assert_eq!(state.phase(), SessionState::Completed);
    assert_eq!(state.outcome(), Some(RunOutcome::Passed));
    assert!(state.error.is_none());
    assert_eq!(state.last_seq, 229);
    assert_eq!(
        ids(&state),
        [
            "auth.otp",
            "auth.sign-in",
            "auth.sign-in-open-settings",
            "home.details-sheet",
            "pay.delete-card",
            "pay.single-use-card",
        ]
    );
    assert!(state.flows.iter().all(|f| {
        f.result
            .as_ref()
            .is_some_and(|r| r.status == RunResultStatus::Passed)
    }));
    assert_eq!(state.finished_flow_count(), 6);
    assert_eq!(state.passed_flow_count(), 6);
    assert_eq!(state.failed_flow_count(), 0);
    let counts: Vec<usize> = state.flows.iter().map(|f| f.steps.len()).collect();
    assert_eq!(counts, [11, 5, 6, 7, 26, 16]);
    let steps: Vec<_> = state.flows.iter().flat_map(|f| &f.steps).collect();
    assert!(steps.iter().all(|s| {
        s.result
            .as_ref()
            .is_some_and(|r| r.status == StepStatus::Passed)
    }));
    assert_eq!(steps[0].intent, "Open the sign-in screen");
}

#[tokio::test]
async fn a_called_flows_steps_are_in_the_flow_that_called_it() {
    // Given a run with a flow that calls two others
    let state = state("fixture-flows").await;

    // When the caller is looked up
    let delete_card = state
        .flows
        .iter()
        .find(|f| f.id.as_str() == "pay.delete-card")
        .unwrap();

    // Then it holds their steps, and they aren't listed again
    let owners: HashSet<&str> = delete_card
        .steps
        .iter()
        .map(|s| s.flow_id.as_str())
        .collect();
    assert_eq!(
        owners,
        HashSet::from(["pay.delete-card", "auth.sign-in", "pay.single-use-card"])
    );
    assert_eq!(
        state
            .flows
            .iter()
            .filter(|f| f.id.as_str() == "auth.sign-in")
            .count(),
        1
    );
}

#[tokio::test]
async fn the_run_knows_where_it_ran_and_what_it_wrote() {
    // When a green run is reduced
    let state = state("fixture-flows").await;

    // Then it has the setup, artifacts by owner and duration
    let setup = &state.run.as_ref().unwrap().setup;
    assert_eq!(setup.device_name, "Crampet run-sessions");
    assert_eq!(setup.environment.as_deref(), Some("local"));
    // The driver's log is the session's; a flow's evidence is its own (D30).
    assert_eq!(state.artifacts, ["driver.log"]);
    let otp = state
        .flows
        .iter()
        .find(|f| f.id.as_str() == "auth.otp")
        .unwrap();
    assert!(
        otp.artifacts
            .contains(&"auth.otp/001-s1.snapshot.json".to_owned())
    );
    assert!(otp.artifacts.iter().all(|a| a.starts_with("auth.otp/")));
    assert_eq!(state.duration(), Some(Duration::from_secs(134)));
}

#[tokio::test]
async fn the_flows_texts_name_flows_and_their_steps() {
    // When a green run is reduced
    let state = state("fixture-flows").await;

    // Then names and step definitions come from the logged texts, called flows included
    assert_eq!(
        state.name(&FlowId::new("auth.otp")),
        Some("Sign in with a one-time code")
    );
    assert_eq!(state.name(&FlowId::new("nope.missing")), None);
    let first = &state.flows[0].steps[0];
    assert_eq!(
        state.definition(first).map(|row| row.intent),
        Some(first.intent.clone())
    );
    // A called flow's step is found in the called flow's text.
    let delete_card = state
        .flows
        .iter()
        .find(|f| f.id.as_str() == "pay.delete-card")
        .unwrap();
    let called = delete_card
        .steps
        .iter()
        .find(|s| s.flow_id.as_str() == "auth.sign-in")
        .unwrap();
    assert_eq!(
        state.definition(called).map(|row| row.intent),
        Some(called.intent.clone())
    );
}

#[tokio::test]
async fn a_cancelled_run_stops_where_it_was() {
    // When a run cancelled in its first step is reduced
    let state = state("cancelled-run").await;

    // Then that step stays running but nothing is live
    assert_eq!(state.phase(), SessionState::Cancelled);
    assert_eq!(state.reached_phase(), SessionState::Executing);
    assert_eq!(state.outcome(), Some(RunOutcome::Cancelled));
    assert!(state.error.is_none());
    assert_eq!(ids(&state), ["auth.otp"]);
    assert!(state.flows[0].is_running());
    let running: Vec<bool> = state.flows[0]
        .steps
        .iter()
        .map(ProgressStep::is_running)
        .collect();
    assert_eq!(running, [true]);
    assert!(!state.flows[0].is_live());
    assert_eq!(state.finished_flow_count(), 0);
}

#[tokio::test]
async fn a_run_whose_process_died_is_abandoned_where_it_stopped() {
    // When a log with no end is reduced
    let state = state("orphaned-run").await;

    // Then it's abandoned, stopped in its fourth step
    assert_eq!(state.phase(), SessionState::Abandoned);
    assert!(state.phase().is_terminal());
    assert_eq!(state.reached_phase(), SessionState::Executing);
    assert_eq!(state.outcome(), Some(RunOutcome::Error));
    assert!(state.error.is_none());
    // Fourteen entries were logged; the last, which nothing wrote, is the one that ends it.
    assert_eq!(state.last_seq, 15);
    assert_eq!(
        state.ended_at,
        state.started_at.map(|at| at + Duration::from_secs(102))
    );
    assert_eq!(state.duration(), Some(Duration::from_secs(102)));
    assert_eq!(ids(&state), ["auth.otp"]);
    let flow = &state.flows[0];
    let paths: Vec<String> = flow.steps.iter().map(|s| s.path.to_string()).collect();
    assert_eq!(paths, ["s1", "s2", "s3", "s4"]);
    let running: Vec<bool> = flow.steps.iter().map(ProgressStep::is_running).collect();
    assert_eq!(running, [false, false, false, true]);
    // Over, so nothing in it is live.
    assert!(flow.is_stopped && !flow.is_live());
    let live: Vec<bool> = flow.steps.iter().map(ProgressStep::is_live).collect();
    assert_eq!(live, [false, false, false, false]);
    let stopped: Vec<bool> = flow.steps.iter().map(|s| s.is_stopped).collect();
    assert_eq!(stopped, [false, false, false, true]);
    assert_eq!(state.finished_flow_count(), 0);
}

#[tokio::test]
async fn the_abandoned_entry_is_added_after_the_logs_last_at_its_time() {
    // Given a log of fourteen entries that nothing ended
    // When it's replayed from the start, from the added entry and from past it
    let mut all = entries("orphaned-run", 1).await;
    let rest = entries("orphaned-run", 15).await;
    let none = entries("orphaned-run", 16).await;

    // Then one entry ends it, and is all a reader past the log gets
    let end = all.pop().unwrap();
    assert_eq!(all.len(), 14);
    assert_eq!(end.seq, 15);
    assert_eq!(Some(end.at), all.last().map(|e| e.at));
    assert_eq!(
        end.event,
        SessionEvent::StateChanged {
            state: SessionState::Abandoned,
            error: None
        }
    );
    assert_eq!(rest.iter().map(|e| e.seq).collect::<Vec<_>>(), [15]);
    assert_eq!(none.len(), 0);
}

#[tokio::test]
async fn replaying_in_pieces_gives_the_same_state() {
    // Given the state of the whole log
    let whole = state("fixture-flows").await;

    // When it's applied in two reads
    let mut pieces = RunViewState::default();
    for entry in entries("fixture-flows", 1).await {
        if entry.seq <= 100 {
            pieces.apply(&entry);
        }
    }
    for entry in entries("fixture-flows", pieces.last_seq + 1).await {
        pieces.apply(&entry);
    }

    // Then the states match
    assert_eq!(pieces, whole);
}
