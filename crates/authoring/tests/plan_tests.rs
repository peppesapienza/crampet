//! Ported from `PlanTests`: a plan's invariants, and its review: edits replace it whole (D52),
//! and approval waits for answers.

mod support;

use crampet_authoring::plan::Question;
use crampet_authoring::session::{Input, State};
use crampet_authoring::{AuthoringEvent as Event, Plan, PlanRequest};
use crampet_primitives::error::Code;
use crampet_primitives::{CrampetError, FlowId};
use support::session::{expect_refused, plan, session};

fn strings(items: &[&str]) -> Vec<String> {
    items.iter().map(|&item| item.to_owned()).collect()
}

fn flows(items: &[&str]) -> Vec<FlowId> {
    items.iter().map(|&item| FlowId::new(item)).collect()
}

#[test]
fn allows_a_repeated_intent() {
    let plan = Plan::new(&["Tap Next", "Tap Next"]).unwrap();
    assert_eq!(plan.intents.len(), 2);
}

#[test]
fn refuses_an_invalid_plan() {
    let intents = || strings(&["Open Settings"]);
    let makes: Vec<Result<Plan, CrampetError>> = vec![
        Plan::new(&[]),
        Plan::new(&["Open Settings", " "]),
        Plan::with(intents(), vec![], strings(&[""]), vec![], vec![]),
        Plan::with(intents(), vec![], vec![], strings(&["\t"]), vec![]),
        Plan::with(intents(), vec![], vec![], vec![], vec![Question::new(" ")]),
        Plan::with(
            intents(),
            vec![],
            vec![],
            vec![],
            vec![Question::answered("Who?", "")],
        ),
        Plan::with(
            intents(),
            flows(&["auth.login", "auth.login"]),
            vec![],
            vec![],
            vec![],
        ),
        Plan::with(
            intents(),
            vec![],
            strings(&["HOST", "HOST"]),
            vec![],
            vec![],
        ),
        Plan::with(
            intents(),
            vec![],
            vec![],
            strings(&["PASSWORD", "PASSWORD"]),
            vec![],
        ),
        Plan::with(
            intents(),
            vec![],
            vec![],
            vec![],
            vec![Question::new("Who?"), Question::new("Who?")],
        ),
    ];
    for made in makes {
        assert_eq!(made.unwrap_err().code, Code::InvalidArguments);
    }
}

#[test]
fn refuses_to_approve_while_a_question_is_open() {
    let asking = Plan::with(
        strings(&["Sign in", "Open Settings"]),
        vec![],
        vec![],
        vec![],
        vec![
            Question::new("Which test user?"),
            Question::new("Light or dark?"),
        ],
    )
    .unwrap();
    let mut session = session(State::Planning);
    session.handle(Input::Planned(asking.clone())).unwrap();

    let error = session.handle(Input::ApprovePlan).unwrap_err();
    assert_eq!(error.message, "The plan asks “Which test user?”");
    assert_eq!(session.state(), State::AwaitingPlanReview);

    let answered = Plan::with(
        asking.intents.clone(),
        vec![],
        vec![],
        vec![],
        vec![
            Question::answered("Which test user?", "qa@example.com"),
            Question::answered("Light or dark?", "Either"),
        ],
    )
    .unwrap();
    assert_eq!(
        session.handle(Input::EditPlan(answered.clone())).unwrap(),
        [Event::PlanEdited(answered.clone())]
    );
    assert_eq!(
        session.plan().unwrap().unanswered_questions(),
        Vec::<&Question>::new()
    );
    assert_eq!(
        session.handle(Input::ApprovePlan).unwrap(),
        [
            Event::PlanApproved(answered),
            Event::StateChanged(State::Preparing)
        ]
    );
}

#[test]
fn refuses_a_flow_the_project_lacks() {
    let unknown = Plan::with(
        strings(&["Open Settings"]),
        flows(&["auth.sso"]),
        vec![],
        vec![],
        vec![],
    )
    .unwrap();

    let error = expect_refused(Input::Planned(unknown.clone()), State::Planning);
    assert_eq!(
        error.message,
        "The plan reuses `auth.sso`, which the project lacks"
    );
    expect_refused(Input::EditPlan(unknown), State::AwaitingPlanReview);
}

#[test]
fn uses_only_what_the_request_has() {
    let request = PlanRequest {
        vars: strings(&["EMAIL"]),
        secrets: strings(&["PASSWORD"]),
        ..PlanRequest::new("Sign in", vec![])
    };
    let go = || strings(&["Go"]);

    Plan::with(
        go(),
        vec![],
        strings(&["EMAIL"]),
        strings(&["PASSWORD"]),
        vec![],
    )
    .unwrap()
    .check(&request)
    .unwrap();
    let variable = Plan::with(go(), vec![], strings(&["PASSWORD"]), vec![], vec![])
        .unwrap()
        .check(&request)
        .unwrap_err();
    assert_eq!(
        variable.message,
        "The plan uses the variable `PASSWORD`, which the project lacks"
    );
    let secret = Plan::with(go(), vec![], vec![], strings(&["EMAIL"]), vec![])
        .unwrap()
        .check(&request)
        .unwrap_err();
    assert_eq!(
        secret.message,
        "The plan uses the secret `EMAIL`, which the project lacks"
    );
    let flow = Plan::with(go(), flows(&["auth.sso"]), vec![], vec![], vec![])
        .unwrap()
        .check(&request)
        .unwrap_err();
    assert_eq!(
        flow.message,
        "The plan reuses `auth.sso`, which the project lacks"
    );
}

#[test]
fn keeps_the_plan_while_revising_it() {
    let mut session = session(State::AwaitingPlanReview);
    session
        .handle(Input::RevisePlan {
            feedback: "Skip the login".to_owned(),
        })
        .unwrap();
    // Engine sends it back to the Planner with the feedback (`planner::Revision`).
    assert_eq!(session.plan(), Some(&plan()));

    let revised = Plan::new(&["Open Settings"]).unwrap();
    session.handle(Input::Planned(revised.clone())).unwrap();
    assert_eq!(session.plan(), Some(&revised));
}
