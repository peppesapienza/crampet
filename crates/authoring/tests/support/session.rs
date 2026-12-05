//! Sessions in each state, along the happy path where there is one (`AuthoringSessionTests`).

use std::collections::HashSet;

use crampet_authoring::session::{Input, State};
use crampet_authoring::{AuthoringSession, ExplorationReport, Plan};
use crampet_flows::Flow;
use crampet_primitives::error::Code;
use crampet_primitives::{CrampetError, FlowId, ProjectId, SessionId};

pub fn plan() -> Plan {
    Plan::with(
        vec!["Open Settings".to_owned()],
        vec![FlowId::new("auth.login")],
        Vec::new(),
        Vec::new(),
        Vec::new(),
    )
    .unwrap()
}

pub fn edited() -> Plan {
    Plan::new(&["Open Settings", "Turn on Dark Mode"]).unwrap()
}

pub fn report() -> ExplorationReport {
    ExplorationReport::new(
        "Opened Settings",
        vec!["Settings shows the user's email".to_owned()],
    )
}

pub fn error() -> CrampetError {
    CrampetError::new(Code::TargetNotFound, "No Settings tab")
}

pub fn draft() -> Flow {
    Flow::parse(
        "crampet: 0
id: settings.open
name: Open settings
intent: Open the settings
steps:
  - id: s1
    intent: Settings shows
    assertVisible: { selector: { id: settings.title } }
",
        None,
    )
    .unwrap()
}

/// The inputs that reach each state from the start, along the happy path where there is one.
pub fn path(to: State) -> Vec<Input> {
    let then = |state: State, input: Input| {
        let mut inputs = path(state);
        inputs.push(input);
        inputs
    };
    match to {
        State::Planning => Vec::new(),
        State::AwaitingPlanReview => then(State::Planning, Input::Planned(plan())),
        State::Preparing => then(State::AwaitingPlanReview, Input::ApprovePlan),
        State::Exploring => then(State::Preparing, Input::Prepared),
        State::NeedsInput => then(
            State::Exploring,
            Input::Asked {
                question: "Which account?".to_owned(),
            },
        ),
        State::AwaitingReview => then(State::Exploring, Input::Explored(report())),
        State::Synthesizing => then(State::AwaitingReview, Input::ApproveRecording),
        State::Verifying => then(State::Synthesizing, Input::Synthesized(Box::new(draft()))),
        State::AwaitingSave => then(State::Verifying, Input::Verified),
        State::Done => then(
            State::AwaitingSave,
            Input::Saved(FlowId::new("settings.open")),
        ),
        State::Failed => vec![Input::Fail(error())],
        State::Cancelled => vec![Input::Cancel],
    }
}

pub fn start(max_synthesis_attempts: usize) -> AuthoringSession {
    AuthoringSession::start(
        SessionId::new(),
        ProjectId::new("p"),
        "Open the settings",
        HashSet::from([FlowId::new("auth.login"), FlowId::new("auth.logout")]),
        max_synthesis_attempts,
    )
    .unwrap()
    .0
}

pub fn session(state: State) -> AuthoringSession {
    session_with(state, AuthoringSession::DEFAULT_SYNTHESIS_ATTEMPTS)
}

pub fn session_with(state: State, max_synthesis_attempts: usize) -> AuthoringSession {
    let mut session = start(max_synthesis_attempts);
    for input in path(state) {
        session.handle(input).unwrap();
    }
    assert_eq!(session.state(), state);
    session
}

/// Expects `state` to refuse `input`, unchanged, and returns why.
pub fn expect_refused(input: Input, state: State) -> CrampetError {
    let mut session = session(state);
    let before = session.clone();
    let error = session.handle(input).unwrap_err();
    assert_eq!(error.code, Code::InvalidArguments);
    assert_eq!(session, before);
    error
}
