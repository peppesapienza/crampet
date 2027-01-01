use std::time::{Duration, SystemTime};

use crampet_execution::RunResultStatus;
use crampet_primitives::error::Code;
use crampet_primitives::{CrampetError, FlowId};

use super::*;
use crate::session_event::FlowText;

fn intent(id: &str) -> EvalIntent {
    EvalIntent {
        id: id.to_owned(),
        intent: format!("Do {id}"),
        launch_arguments: Vec::new(),
    }
}

fn entries(events: Vec<(u64, SessionEvent)>) -> Vec<SessionEntry> {
    let start = SystemTime::UNIX_EPOCH + Duration::from_hours(500_000);
    events
        .into_iter()
        .enumerate()
        .map(|(seq, (seconds, event))| SessionEntry {
            seq: seq as u64 + 1,
            at: start + Duration::from_secs(seconds),
            event,
        })
        .collect()
}

fn state(state: AuthoringState) -> SessionEvent {
    SessionEvent::AuthoringStateChanged { state, error: None }
}

fn spent(role: &str, turns: i64, cost_usd: f64) -> SessionEvent {
    SessionEvent::AgentSpent {
        role: role.to_owned(),
        turns,
        cost_usd,
    }
}

fn draft(attempt: i64) -> SessionEvent {
    SessionEvent::DraftSynthesized {
        attempt,
        flow: FlowText {
            id: FlowId::new("eval.x"),
            text: String::new(),
        },
    }
}

fn authored() -> IntentReport {
    let mut report = IntentReport::from_entries(
        &intent("sign-in"),
        &entries(vec![
            (0, state(AuthoringState::Planning)),
            (
                1,
                SessionEvent::AgentStarted {
                    role: "planner".to_owned(),
                    model: "claude-sonnet-5-5".to_owned(),
                },
            ),
            (2, spent("planner", 1, 0.01)),
            (
                3,
                SessionEvent::AgentStarted {
                    role: "operator".to_owned(),
                    model: "claude-sonnet-5-5".to_owned(),
                },
            ),
            (
                4,
                SessionEvent::QuestionAsked {
                    question: "Which user?".to_owned(),
                    confirms: Vec::new(),
                },
            ),
            (5, spent("operator", 6, 0.04)),
            (6, spent("operator", 3, 0.02)),
            (7, draft(1)),
            (8, draft(2)),
            (
                9,
                SessionEvent::FlowSaved {
                    flow_id: FlowId::new("eval.sign-in"),
                    path: "eval/sign-in.flow.yaml".to_owned(),
                },
            ),
            (90, state(AuthoringState::Done)),
        ]),
    );
    report.rerun = Some(RunResultStatus::Passed);
    report
}

/// A session that spent 5 turns and failed with `error` after a minute.
fn failed(error: &str) -> IntentReport {
    let end = SessionEvent::AuthoringStateChanged {
        state: AuthoringState::Failed,
        error: Some(CrampetError::new(Code::BudgetExceeded, error)),
    };
    IntentReport::from_entries(
        &intent("otp"),
        &entries(vec![(0, spent("operator", 5, 0.5)), (60, end)]),
    )
}

#[test]
fn a_session_s_events_sum_into_its_row() {
    // Given a session that saved a flow which passed its rerun
    let mut report = authored();

    // Then its events are summed, and it is verified
    assert_eq!(report.state, Some(AuthoringState::Done));
    assert!(report.saved);
    assert_eq!(report.turns, 10);
    assert!((report.cost_usd - 0.07).abs() < 1e-9);
    assert_eq!(report.drafts, 2);
    assert_eq!(report.questions, 1);
    assert_eq!(report.wall_clock_ms, 90_000);
    assert_eq!(report.models.len(), 2);
    assert_eq!(report.roles["planner"].turns, 1);
    assert_eq!(report.roles["operator"].turns, 9);
    assert!(report.verified());

    // Then not verified once its flow fails its own run
    report.rerun = Some(RunResultStatus::Failed);
    assert!(!report.verified());
}

#[test]
fn a_failed_session_keeps_its_error_and_is_not_verified() {
    // Given / When
    let report = failed("Budget spent");

    // Then the row carries the failure
    assert_eq!(report.state, Some(AuthoringState::Failed));
    assert_eq!(report.error.as_deref(), Some("Budget spent"));
    assert!(!report.saved);
    assert!(!report.verified());
}

#[test]
fn no_events_make_an_empty_row() {
    // When a report is read from no events
    let report = IntentReport::from_entries(&intent("none"), &[]);

    // Then it has no state and took no time
    assert_eq!(report.state, None);
    assert_eq!(report.wall_clock_ms, 0);
}

#[test]
fn totals_add_up_the_rows() {
    // Given an authored row and a failed one
    let rows = vec![authored(), failed("Budget spent")];

    // When they are totalled
    let report = EvalReport::new(SystemTime::UNIX_EPOCH, rows);

    // Then the totals sum both rows
    assert_eq!(report.totals.intents, 2);
    assert_eq!(report.totals.authored, 1);
    assert_eq!(report.totals.verified, 1);
    assert_eq!(report.totals.turns, 15);
    assert!((report.totals.cost_usd - 0.57).abs() < 1e-9);
    assert_eq!(report.totals.wall_clock_ms, 150_000);
    assert_eq!(report.totals.roles["operator"].turns, 14);
    assert_eq!(report.totals.roles["planner"].turns, 1);
    assert_eq!(report.started_at, "1970-01-01T00:00:00Z");
}

#[test]
fn the_table_has_a_row_per_intent_and_the_totals() {
    // Given a failure whose error would break a cell
    let rows = vec![authored(), failed("a | b\nand more")];

    // When the table is written
    let table = EvalReport::new(SystemTime::UNIX_EPOCH, rows).table();

    // Then the error stays in one cell
    let lines: Vec<&str> = table.lines().collect();
    assert_eq!(lines.len(), 7);
    assert_eq!(
        lines[2],
        "| sign-in | yes | yes | 2 | 1 | 10 | $0.07 | 1.5 min | claude-sonnet-5-5 |"
    );
    assert_eq!(
        lines[3],
        "| otp | no: a / b | no | 0 | 0 | 5 | $0.50 | 1.0 min |  |"
    );
    assert_eq!(
        lines[4],
        "| **Total** | 1/2 | 1/2 | | | 15 | $0.57 | 2.5 min | |"
    );
    assert_eq!(
        lines[6],
        "By role: operator 14 turns $0.56, planner 1 turn $0.01."
    );
}

#[test]
fn a_long_error_is_cut_short_in_the_table() {
    // When a long error becomes a cell
    let cut = cell(&"x".repeat(150));

    // Then it is cut at 100 characters
    assert_eq!(cut, format!("{}…", "x".repeat(100)));
}

#[test]
fn a_rerun_that_gave_no_result_shows_why_in_the_table() {
    // A row whose rerun has only an error
    let mut row = authored();
    row.rerun = None;
    row.rerun_error = Some("The run ended without the flow's result".to_owned());

    // When the table is written
    let table = EvalReport::new(SystemTime::UNIX_EPOCH, vec![row]).table();

    // Then the row shows the error
    assert!(
        table.contains("| sign-in | yes | no: The run ended without the flow's result |"),
        "{table}"
    );
}

#[test]
fn the_json_names_its_fields_in_camel_case() {
    // When the report is written as JSON
    let json = EvalReport::new(SystemTime::UNIX_EPOCH, vec![authored()]).json();

    // Then its fields are camel case
    let value: serde_json::Value = serde_json::from_str(&json).unwrap();
    assert_eq!(value["schemaVersion"], 2);
    assert_eq!(value["totals"]["verified"], 1);
    assert_eq!(value["intents"][0]["rerun"], "passed");
    assert_eq!(value["intents"][0]["wallClockMs"], 90_000);
    assert_eq!(
        value["intents"][0]["models"]["operator"],
        "claude-sonnet-5-5"
    );
    assert!(value["intents"][0]["costUSD"].is_number());
}

#[test]
fn an_eval_set_reads_from_json() {
    // When a set is read
    let set = EvalSet::from_json(
        r#"{"intents":[{"id":"sign-in_2","intent":"Do a","launchArguments":["-x"]},{"id":"b","intent":"Do b"}]}"#,
    )
    .unwrap();

    // Then launch arguments are optional
    assert_eq!(set.intents[0].launch_arguments, vec!["-x".to_owned()]);
    assert_eq!(set.intents[1].launch_arguments, Vec::<String>::new());
}

#[test]
fn an_eval_set_refuses_ids_that_repeat_or_cannot_make_a_flow_id() {
    let one = |id: &str| format!(r#"{{"intents":[{{"id":"{id}","intent":"x"}}]}}"#);
    let repeated = r#"{"intents":[{"id":"a","intent":"x"},{"id":"a","intent":"y"}]}"#;
    // Each set with a bad id
    for text in [
        repeated.to_owned(),
        one("../escape"),
        one("a/b"),
        one(""),
        one("two words"),
        one("a..b"),
    ] {
        // When / then it is refused
        let error = EvalSet::from_json(&text).unwrap_err();
        assert_eq!(error.code, Code::InvalidArguments, "{text}");
    }
    // An intent is required.
    assert!(EvalSet::from_json(r#"{"intents":[{"id":"a"}]}"#).is_err());
}

#[test]
fn the_reviewer_approves_and_answers_every_review() {
    // A hurried reviewer
    let mut reviewer = HurriedReviewer::default();
    for (waiting, reply) in [
        (AuthoringState::Planning, None),
        (
            AuthoringState::AwaitingPlanReview,
            Some(AuthoringReply::ApprovePlan),
        ),
        (
            AuthoringState::AwaitingReview,
            Some(AuthoringReply::ApproveRecording),
        ),
        (AuthoringState::AwaitingSave, Some(AuthoringReply::Save)),
    ] {
        // When / then each state gets its reply
        assert_eq!(reviewer.reply(&state(waiting)), reply, "{waiting:?}");
    }
}

#[test]
fn the_reviewer_answers_a_plan_s_open_questions_before_approving_it() {
    // Given a proposed plan with a question
    let plan = PlanRecord {
        intents: vec!["Sign in".to_owned()],
        reused_flows: Vec::new(),
        vars: Vec::new(),
        secrets: Vec::new(),
        questions: vec![crate::session_event::PlanQuestion {
            text: "Which user?".to_owned(),
            answer: None,
        }],
    };
    let mut reviewer = HurriedReviewer::default();
    assert_eq!(reviewer.reply(&SessionEvent::PlanProposed { plan }), None);

    // When it waits for the plan's review
    let Some(AuthoringReply::EditPlan(edited)) =
        reviewer.reply(&state(AuthoringState::AwaitingPlanReview))
    else {
        panic!("expected the plan's questions answered");
    };

    // Then it answers, and approves the edited plan
    assert_eq!(
        edited.questions[0].answer.as_deref(),
        Some("Use the defaults")
    );
    assert_eq!(
        reviewer.reply(&SessionEvent::PlanEdited { plan: edited }),
        Some(AuthoringReply::ApprovePlan)
    );
}

#[test]
fn the_reviewer_allows_once_what_the_operator_asks_to_confirm() {
    // Given a question that confirms a label, and one that doesn't
    let mut reviewer = HurriedReviewer::default();
    for (confirms, reply) in [
        (vec!["Delete".to_owned()], AuthoringReply::allow_once()),
        (
            Vec::new(),
            AuthoringReply::answer("Go ahead as you think best"),
        ),
    ] {
        let asked = SessionEvent::QuestionAsked {
            question: "Delete it?".to_owned(),
            confirms,
        };
        assert_eq!(reviewer.reply(&asked), None);

        // When / then it replies as the question asks
        assert_eq!(
            reviewer.reply(&state(AuthoringState::NeedsInput)),
            Some(reply)
        );
    }
}
