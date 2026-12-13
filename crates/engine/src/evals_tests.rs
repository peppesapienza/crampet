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

#[test]
fn a_session_s_events_sum_into_its_row() {
    let report = authored();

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
}

#[test]
fn a_failed_session_keeps_its_error_and_is_not_verified() {
    let report = IntentReport::from_entries(
        &intent("otp"),
        &entries(vec![
            (0, state(AuthoringState::Planning)),
            (3, spent("operator", 80, 1.5)),
            (
                4,
                SessionEvent::AuthoringStateChanged {
                    state: AuthoringState::Failed,
                    error: Some(CrampetError::new(Code::BudgetExceeded, "Budget spent")),
                },
            ),
        ]),
    );

    assert_eq!(report.state, Some(AuthoringState::Failed));
    assert_eq!(report.error.as_deref(), Some("Budget spent"));
    assert!(!report.saved);
    assert!(!report.verified());
}

#[test]
fn a_flow_that_fails_its_own_run_is_authored_but_not_verified() {
    let mut report = authored();
    report.rerun = Some(RunResultStatus::Failed);

    assert!(!report.verified());
}

#[test]
fn no_events_make_an_empty_row() {
    let report = IntentReport::from_entries(&intent("none"), &[]);

    assert_eq!(report.state, None);
    assert_eq!(report.wall_clock_ms, 0);
}

#[test]
fn totals_add_up_the_rows() {
    let failed = IntentReport::from_entries(
        &intent("otp"),
        &entries(vec![
            (0, spent("operator", 5, 0.5)),
            (60, state(AuthoringState::Failed)),
        ]),
    );
    let report = EvalReport::new(SystemTime::UNIX_EPOCH, vec![authored(), failed]);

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
    let failed = IntentReport::from_entries(
        &intent("otp"),
        &entries(vec![(
            0,
            SessionEvent::AuthoringStateChanged {
                state: AuthoringState::Failed,
                error: Some(CrampetError::new(Code::BudgetExceeded, "a | b")),
            },
        )]),
    );
    let table = EvalReport::new(SystemTime::UNIX_EPOCH, vec![authored(), failed]).table();
    let lines: Vec<&str> = table.lines().collect();

    assert_eq!(lines.len(), 7);
    assert_eq!(
        lines[2],
        "| sign-in | yes | yes | 2 | 1 | 10 | $0.07 | 1.5 min | claude-sonnet-5-5 |"
    );
    assert_eq!(
        lines[3],
        "| otp | no: a / b | no | 0 | 0 | 0 | $0.00 | 0.0 min |  |"
    );
    assert_eq!(
        lines[4],
        "| **Total** | 1/2 | 1/2 | | | 10 | $0.07 | 1.5 min | |"
    );
    assert_eq!(
        lines[6],
        "By role: operator 9 turns $0.06, planner 1 turn $0.01."
    );
}

#[test]
fn the_json_names_its_fields_in_camel_case() {
    let json = EvalReport::new(SystemTime::UNIX_EPOCH, vec![authored()]).json();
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
fn an_eval_set_reads_from_json_and_refuses_repeated_ids() {
    let set = EvalSet::from_json(
        r#"{"intents":[{"id":"a","intent":"Do a","launchArguments":["-x"]},{"id":"b","intent":"Do b"}]}"#,
    )
    .unwrap();
    assert_eq!(set.intents[0].launch_arguments, vec!["-x".to_owned()]);
    assert_eq!(set.intents[1].launch_arguments, Vec::<String>::new());

    let repeated =
        EvalSet::from_json(r#"{"intents":[{"id":"a","intent":"x"},{"id":"a","intent":"y"}]}"#);
    assert_eq!(repeated.unwrap_err().code, Code::InvalidArguments);
    assert!(EvalSet::from_json(r#"{"intents":[{"id":"a"}]}"#).is_err());
}

#[test]
fn the_reviewer_approves_and_answers_every_review() {
    let mut reviewer = HurriedReviewer::default();
    assert_eq!(reviewer.reply(&state(AuthoringState::Planning)), None);
    assert_eq!(
        reviewer.reply(&state(AuthoringState::AwaitingPlanReview)),
        Some(AuthoringReply::ApprovePlan)
    );
    assert!(matches!(
        reviewer.reply(&state(AuthoringState::NeedsInput)),
        Some(AuthoringReply::Answer { .. })
    ));
    assert_eq!(
        reviewer.reply(&state(AuthoringState::AwaitingReview)),
        Some(AuthoringReply::ApproveRecording)
    );
    assert_eq!(
        reviewer.reply(&state(AuthoringState::AwaitingSave)),
        Some(AuthoringReply::Save)
    );
}

#[test]
fn the_reviewer_answers_a_plan_s_open_questions_before_approving_it() {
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

    let Some(AuthoringReply::EditPlan(edited)) =
        reviewer.reply(&state(AuthoringState::AwaitingPlanReview))
    else {
        panic!("expected the plan's questions answered");
    };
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
fn a_long_error_is_cut_short_in_the_table() {
    let long = "x".repeat(150);
    assert_eq!(cell(&long), format!("{}…", "x".repeat(100)));
    assert_eq!(cell("first | line\nsecond"), "first / line");
}

#[test]
fn an_eval_set_refuses_an_id_that_cannot_make_a_flow_id() {
    for id in ["../escape", "a/b", "", "two words", "a..b"] {
        let text = format!(r#"{{"intents":[{{"id":"{id}","intent":"x"}}]}}"#);
        assert_eq!(
            EvalSet::from_json(&text).unwrap_err().code,
            Code::InvalidArguments,
            "{id:?}"
        );
    }
    assert!(EvalSet::from_json(r#"{"intents":[{"id":"sign-in_2","intent":"x"}]}"#).is_ok());
}

#[test]
fn the_reviewer_allows_once_what_the_operator_asks_to_confirm() {
    let mut reviewer = HurriedReviewer::default();
    let asked = |confirms: Vec<String>| SessionEvent::QuestionAsked {
        question: "Delete it?".to_owned(),
        confirms,
    };
    assert_eq!(reviewer.reply(&asked(vec!["Delete".to_owned()])), None);
    assert_eq!(
        reviewer.reply(&state(AuthoringState::NeedsInput)),
        Some(AuthoringReply::allow_once())
    );

    assert_eq!(reviewer.reply(&asked(Vec::new())), None);
    assert_eq!(
        reviewer.reply(&state(AuthoringState::NeedsInput)),
        Some(AuthoringReply::answer("Go ahead as you think best"))
    );
}

#[test]
fn a_rerun_that_gave_no_result_shows_why_in_the_table() {
    let mut row = authored();
    row.rerun = None;
    row.rerun_error = Some("The run ended without the flow's result".to_owned());
    let table = EvalReport::new(SystemTime::UNIX_EPOCH, vec![row]).table();

    assert!(
        table.contains("| sign-in | yes | no: The run ended without the flow's result |"),
        "{table}"
    );
}
