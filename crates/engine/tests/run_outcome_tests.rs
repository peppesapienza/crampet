//! `RunOutcomeTests.swift`.

use crampet_engine::RunOutcome;
use crampet_engine::session_event::{FlowRecord, SessionState};
use crampet_execution::RunResultStatus;
use crampet_primitives::FlowId;

fn flow(status: RunResultStatus) -> FlowRecord {
    FlowRecord {
        flow_id: FlowId::new("a"),
        status,
        duration_ms: 0,
        stopped_at: None,
        error: None,
        app_state: None,
    }
}

#[test]
fn precedence() {
    use RunResultStatus::{Error, Failed, Passed};
    let cases = [
        (
            SessionState::Completed,
            vec![Passed, Passed],
            RunOutcome::Passed,
        ),
        (
            SessionState::Completed,
            vec![Passed, Failed],
            RunOutcome::Failed,
        ),
        (
            SessionState::Completed,
            vec![Passed, Error],
            RunOutcome::Error,
        ),
        // A failure is the app's: a driver that dies in a later flow doesn't hide it.
        (SessionState::Error, vec![Failed, Error], RunOutcome::Failed),
        (SessionState::Error, vec![Passed], RunOutcome::Error),
        (SessionState::Cancelled, vec![Failed], RunOutcome::Cancelled),
        (SessionState::Executing, vec![Passed], RunOutcome::Error),
        // Its process died: the flows that finished still count.
        (SessionState::Abandoned, vec![Passed], RunOutcome::Error),
        (SessionState::Abandoned, vec![Failed], RunOutcome::Failed),
    ];
    for (state, results, outcome) in cases {
        let results: Vec<FlowRecord> = results.into_iter().map(flow).collect();
        assert_eq!(RunOutcome::new(Some(state), &results), outcome, "{state:?}");
    }
}

#[test]
fn a_session_that_never_reported_is_an_error() {
    assert_eq!(RunOutcome::new(None, &[]), RunOutcome::Error);
}
