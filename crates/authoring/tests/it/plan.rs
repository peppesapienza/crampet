//! A plan's invariants, and its review: edits replace it whole (D52), and approval waits for
//! answers.

use crate::support;

use crampet_authoring::plan::Question;
use crampet_authoring::session::{Input, State};
use crampet_authoring::{AuthoringEvent as Event, Plan, PlanRequest};
use crampet_primitives::FlowId;
use crampet_primitives::error::Code;
use support::session::{expect_refused, plan, session};

fn strings(items: &[&str]) -> Vec<String> {
    items.iter().map(|&item| item.to_owned()).collect()
}

fn flows(items: &[&str]) -> Vec<FlowId> {
    items.iter().map(|&item| FlowId::new(item)).collect()
}

/// A plan of one intent that uses these.
fn using(reused: &[&str], vars: &[&str], secrets: &[&str], questions: Vec<Question>) -> Plan {
    try_using(reused, vars, secrets, questions).unwrap()
}

fn try_using(
    reused: &[&str],
    vars: &[&str],
    secrets: &[&str],
    questions: Vec<Question>,
) -> Result<Plan, crampet_primitives::CrampetError> {
    Plan::with(
        strings(&["Open Settings"]),
        flows(reused),
        strings(vars),
        strings(secrets),
        questions,
    )
}

#[test]
fn a_repeated_intent_is_allowed() {
    // When / Then two identical steps make a plan
    let plan = Plan::new(&["Tap Next", "Tap Next"]).unwrap();
    assert_eq!(plan.intents.len(), 2);
}

#[test]
fn a_plan_with_a_blank_or_repeated_entry_is_refused() {
    let who = || Question::new("Who?");
    for (name, made) in [
        ("no intents", Plan::new(&[])),
        ("blank intent", Plan::new(&["Open Settings", " "])),
        ("blank variable", try_using(&[], &[""], &[], vec![])),
        ("blank secret", try_using(&[], &[], &["\t"], vec![])),
        (
            "blank question",
            try_using(&[], &[], &[], vec![Question::new(" ")]),
        ),
        (
            "blank answer",
            try_using(&[], &[], &[], vec![Question::answered("Who?", "")]),
        ),
        (
            "repeated flow",
            try_using(&["auth.login", "auth.login"], &[], &[], vec![]),
        ),
        (
            "repeated variable",
            try_using(&[], &["HOST", "HOST"], &[], vec![]),
        ),
        (
            "repeated secret",
            try_using(&[], &[], &["PASSWORD", "PASSWORD"], vec![]),
        ),
        (
            "repeated question",
            try_using(&[], &[], &[], vec![who(), who()]),
        ),
    ] {
        // When / Then it isn't a plan
        assert_eq!(made.unwrap_err().code, Code::InvalidArguments, "{name}");
    }
}

#[test]
fn approval_waits_until_every_question_is_answered() {
    // Given a plan with two open questions
    let asking = using(
        &[],
        &[],
        &[],
        vec![
            Question::new("Which test user?"),
            Question::new("Light or dark?"),
        ],
    );
    let mut session = session(State::Planning);
    session.handle(Input::Planned(asking)).unwrap();

    // When approving it
    let error = session.handle(Input::ApprovePlan).unwrap_err();

    // Then the first question is quoted and it stays in review
    assert_eq!(error.message, "The plan asks “Which test user?”");
    assert_eq!(session.state(), State::AwaitingPlanReview);

    // When the edit answers both, and approval follows
    let answered = using(
        &[],
        &[],
        &[],
        vec![
            Question::answered("Which test user?", "qa@example.com"),
            Question::answered("Light or dark?", "Either"),
        ],
    );
    assert_eq!(
        session.handle(Input::EditPlan(answered.clone())).unwrap(),
        [Event::PlanEdited(answered.clone())]
    );

    // Then it's approved
    assert_eq!(
        session.handle(Input::ApprovePlan).unwrap(),
        [
            Event::PlanApproved(answered),
            Event::StateChanged(State::Preparing)
        ]
    );
}

#[test]
fn a_session_refuses_a_plan_that_reuses_a_flow_the_project_lacks() {
    // Given a plan reusing `auth.sso`
    let unknown = using(&["auth.sso"], &[], &[], vec![]);

    // When the Planner proposes it
    let error = expect_refused(Input::Planned(unknown.clone()), State::Planning);

    // Then it's refused, and so is an edit to it
    assert_eq!(
        error.message,
        "The plan reuses `auth.sso`, which the project lacks"
    );
    expect_refused(Input::EditPlan(unknown), State::AwaitingPlanReview);
}

#[test]
fn a_plan_uses_only_what_the_request_has() {
    // Given a request with one variable and one secret
    let request = PlanRequest {
        vars: strings(&["EMAIL"]),
        secrets: strings(&["PASSWORD"]),
        ..PlanRequest::new("Sign in", vec![])
    };

    // When / Then a plan using them is fine
    using(&[], &["EMAIL"], &["PASSWORD"], vec![])
        .check(&request)
        .unwrap();

    // When / Then anything else is named
    for (plan, message) in [
        (
            using(&[], &["PASSWORD"], &[], vec![]),
            "The plan uses the variable `PASSWORD`, which the project lacks",
        ),
        (
            using(&[], &[], &["EMAIL"], vec![]),
            "The plan uses the secret `EMAIL`, which the project lacks",
        ),
        (
            using(&["auth.sso"], &[], &[], vec![]),
            "The plan reuses `auth.sso`, which the project lacks",
        ),
    ] {
        assert_eq!(plan.check(&request).unwrap_err().message, message);
    }
}

#[test]
fn the_plan_is_kept_while_its_revised() {
    // Given a plan in review
    let mut session = session(State::AwaitingPlanReview);

    // When asking for a revision
    session
        .handle(Input::RevisePlan {
            feedback: "Skip the login".to_owned(),
        })
        .unwrap();

    // Then Engine can send it back to the Planner with the feedback (`planner::Revision`)
    assert_eq!(session.plan(), Some(&plan()));

    // When the Planner answers, then the new plan replaces it
    let revised = Plan::new(&["Open Settings"]).unwrap();
    session.handle(Input::Planned(revised.clone())).unwrap();
    assert_eq!(session.plan(), Some(&revised));
}
