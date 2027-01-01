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
fn a_runs_outcome_follows_its_sessions_state_and_flow_results() {
    use RunResultStatus::{Error, Failed, Passed};
    use SessionState::{Abandoned, Cancelled, Completed, Executing};
    let errored = SessionState::Error;
    let cases = [
        (
            "all passed",
            Some(Completed),
            vec![Passed, Passed],
            RunOutcome::Passed,
        ),
        (
            "one failed",
            Some(Completed),
            vec![Passed, Failed],
            RunOutcome::Failed,
        ),
        (
            "one errored",
            Some(Completed),
            vec![Passed, Error],
            RunOutcome::Error,
        ),
        // A failure is the app's: a driver that dies in a later flow doesn't hide it.
        (
            "failed, then the driver died",
            Some(errored),
            vec![Failed, Error],
            RunOutcome::Failed,
        ),
        (
            "session error",
            Some(errored),
            vec![Passed],
            RunOutcome::Error,
        ),
        (
            "cancelled",
            Some(Cancelled),
            vec![Failed],
            RunOutcome::Cancelled,
        ),
        ("not over", Some(Executing), vec![Passed], RunOutcome::Error),
        // Its process died: the flows that finished still count.
        (
            "abandoned",
            Some(Abandoned),
            vec![Passed],
            RunOutcome::Error,
        ),
        (
            "abandoned after a failure",
            Some(Abandoned),
            vec![Failed],
            RunOutcome::Failed,
        ),
        ("never reported", None, vec![], RunOutcome::Error),
    ];
    for (name, state, results, outcome) in cases {
        // Given the flows' results
        let results: Vec<FlowRecord> = results.into_iter().map(flow).collect();

        // When / then the outcome is the row's
        assert_eq!(RunOutcome::new(state, &results), outcome, "{name}");
    }
}
