//! The state machine of docs/03-domain-model.md (D50), every
//! legal transition, every illegal one, and the plan's review.

use crate::support;

use std::collections::HashSet;

use crampet_authoring::session::{Input, State};
use crampet_authoring::{AuthoringEvent as Event, AuthoringSession};
use crampet_primitives::{CrampetError, FlowId, ProjectId, SessionId};
use support::session::{draft, edited, error, expect_refused, plan, report, session, session_with};

struct Transition {
    from: State,
    input: Input,
    to: State,
    /// The events before the state change; it's last when the state changes.
    facts: Vec<Event>,
}

fn transition(from: State, input: Input, to: State, facts: Vec<Event>) -> Transition {
    Transition {
        from,
        input,
        to,
        facts,
    }
}

#[expect(clippy::too_many_lines, reason = "one table")]
fn transitions() -> Vec<Transition> {
    let mut transitions = vec![
        transition(
            State::Planning,
            Input::Planned(plan()),
            State::AwaitingPlanReview,
            vec![Event::PlanProposed(plan())],
        ),
        transition(
            State::AwaitingPlanReview,
            Input::EditPlan(edited()),
            State::AwaitingPlanReview,
            vec![Event::PlanEdited(edited())],
        ),
        transition(
            State::AwaitingPlanReview,
            Input::RevisePlan {
                feedback: "Skip the login".to_owned(),
            },
            State::Planning,
            vec![Event::PlanRevisionRequested {
                feedback: "Skip the login".to_owned(),
            }],
        ),
        transition(
            State::AwaitingPlanReview,
            Input::ApprovePlan,
            State::Preparing,
            vec![Event::PlanApproved(plan())],
        ),
        transition(State::Preparing, Input::Prepared, State::Exploring, vec![]),
        transition(
            State::Exploring,
            Input::Asked {
                question: "Which account?".to_owned(),
            },
            State::NeedsInput,
            vec![Event::QuestionAsked("Which account?".to_owned())],
        ),
        transition(
            State::NeedsInput,
            Input::Answer("The test user".to_owned()),
            State::Exploring,
            vec![Event::QuestionAnswered("The test user".to_owned())],
        ),
        transition(
            State::Exploring,
            Input::Explored(report()),
            State::AwaitingReview,
            vec![Event::ExplorationFinished(report())],
        ),
        transition(
            State::AwaitingReview,
            Input::RejectRecording {
                feedback: "Use the tab bar".to_owned(),
            },
            State::Exploring,
            vec![Event::RecordingRejected {
                feedback: "Use the tab bar".to_owned(),
            }],
        ),
        transition(
            State::AwaitingReview,
            Input::ApproveRecording,
            State::Synthesizing,
            vec![Event::RecordingApproved],
        ),
        transition(
            State::Synthesizing,
            Input::Synthesized(Box::new(draft())),
            State::Verifying,
            vec![Event::DraftSynthesized {
                flow: Box::new(draft()),
                attempt: 1,
            }],
        ),
        transition(
            State::Verifying,
            Input::Verified,
            State::AwaitingSave,
            vec![Event::VerificationPassed],
        ),
        transition(
            State::Verifying,
            Input::VerificationFailed(error()),
            State::Synthesizing,
            vec![Event::VerificationFailed {
                error: error(),
                attempt: 1,
            }],
        ),
        transition(
            State::AwaitingSave,
            Input::Saved(FlowId::new("settings.open")),
            State::Done,
            vec![Event::FlowSaved(FlowId::new("settings.open"))],
        ),
    ];
    for state in State::ALL.into_iter().filter(|state| !state.is_terminal()) {
        transitions.push(transition(
            state,
            Input::Fail(error()),
            State::Failed,
            vec![Event::Failed(error())],
        ));
        transitions.push(transition(state, Input::Cancel, State::Cancelled, vec![]));
    }
    transitions
}

/// One input of each kind, valid in the state that takes it.
fn inputs() -> Vec<Input> {
    let mut inputs: Vec<Input> = Vec::new();
    for transition in transitions() {
        if !inputs.contains(&transition.input) {
            inputs.push(transition.input);
        }
    }
    inputs
}

fn start(intent: &str, attempts: usize) -> Result<(AuthoringSession, Vec<Event>), CrampetError> {
    AuthoringSession::start(
        SessionId::new(),
        ProjectId::new("p"),
        intent,
        HashSet::default(),
        attempts,
    )
}

#[test]
fn a_new_session_starts_planning() {
    // When starting with an intent
    let (session, events) = start(
        "Open the settings",
        AuthoringSession::DEFAULT_SYNTHESIS_ATTEMPTS,
    )
    .unwrap();

    // Then it's planning, and says so
    assert_eq!(session.state(), State::Planning);
    assert_eq!(
        events,
        [
            Event::Started {
                intent: "Open the settings".to_owned()
            },
            Event::StateChanged(State::Planning),
        ]
    );
}

#[test]
fn a_session_needs_an_intent_and_at_least_one_synthesis_attempt() {
    for (name, intent, attempts) in [
        (
            "blank intent",
            " ",
            AuthoringSession::DEFAULT_SYNTHESIS_ATTEMPTS,
        ),
        ("no attempts", "Open the settings", 0),
    ] {
        // When / Then it doesn't start
        assert!(start(intent, attempts).is_err(), "{name}");
    }
}

#[test]
fn every_legal_input_moves_to_its_state_with_its_events() {
    for transition in transitions() {
        // Given a session in the state
        let mut session = session(transition.from);

        // When it takes the input
        let events = session.handle(transition.input).unwrap();

        // Then the facts come first, and the state change last
        assert_eq!(session.state(), transition.to, "{} →", transition.from);
        let mut expected = transition.facts;
        if transition.from != transition.to {
            expected.push(Event::StateChanged(transition.to));
        }
        assert_eq!(events, expected, "{} → {}", transition.from, transition.to);
    }
}

#[test]
fn every_other_input_is_refused_and_changes_nothing() {
    let transitions = transitions();
    for state in State::ALL {
        // Given the inputs the state takes
        let legal: Vec<&Input> = transitions
            .iter()
            .filter(|transition| transition.from == state)
            .map(|transition| &transition.input)
            .collect();
        for input in inputs().into_iter().filter(|input| !legal.contains(&input)) {
            // When it gets another one
            let error = expect_refused(input, state);

            // Then the error names the state
            assert!(
                error
                    .message
                    .ends_with(&format!("while the authoring session is {state}")),
                "{}",
                error.message
            );
        }
    }
}

#[test]
fn the_session_keeps_the_question_report_draft_and_saved_flow_while_they_stand() {
    // Given an exploring session
    let mut session = session(State::Exploring);
    assert_eq!(session.plan(), Some(&plan()));

    // When / Then a question stands until it's answered
    session
        .handle(Input::Asked {
            question: "Which account?".to_owned(),
        })
        .unwrap();
    assert_eq!(session.question(), Some("Which account?"));
    session
        .handle(Input::Answer("The test user".to_owned()))
        .unwrap();
    assert_eq!(session.question(), None);

    // When / Then a report stands until the recording is rejected
    session.handle(Input::Explored(report())).unwrap();
    assert_eq!(session.report(), Some(&report()));
    session
        .handle(Input::RejectRecording {
            feedback: "Use the tab bar".to_owned(),
        })
        .unwrap();
    assert_eq!(session.report(), None);

    // When / Then the draft and the saved flow are kept to the end
    session.handle(Input::Explored(report())).unwrap();
    session.handle(Input::ApproveRecording).unwrap();
    session
        .handle(Input::Synthesized(Box::new(draft())))
        .unwrap();
    assert_eq!(session.draft(), Some(&draft()));
    session.handle(Input::Verified).unwrap();
    session
        .handle(Input::Saved(FlowId::new("settings.open")))
        .unwrap();
    assert_eq!(session.saved_flow(), Some(&FlowId::new("settings.open")));
    assert_eq!(session.error(), None);
}

#[test]
fn a_failed_verification_synthesizes_again_until_the_attempts_run_out() {
    // Given two attempts, verifying the first
    let mut session = session_with(State::Verifying, 2);

    // When it fails, then the second draft fails too
    // Then it synthesizes once more, and then fails
    assert_eq!(
        session.handle(Input::VerificationFailed(error())).unwrap(),
        [
            Event::VerificationFailed {
                error: error(),
                attempt: 1
            },
            Event::StateChanged(State::Synthesizing),
        ]
    );
    assert_eq!(
        session
            .handle(Input::Synthesized(Box::new(draft())))
            .unwrap(),
        [
            Event::DraftSynthesized {
                flow: Box::new(draft()),
                attempt: 2
            },
            Event::StateChanged(State::Verifying),
        ]
    );
    assert_eq!(
        session.handle(Input::VerificationFailed(error())).unwrap(),
        [
            Event::VerificationFailed {
                error: error(),
                attempt: 2
            },
            Event::Failed(error()),
            Event::StateChanged(State::Failed),
        ]
    );
    assert_eq!(session.error(), Some(&error()));
}

#[test]
fn a_blank_text_is_refused() {
    let inputs = [
        (
            State::AwaitingPlanReview,
            Input::RevisePlan {
                feedback: "  ".to_owned(),
            },
        ),
        (
            State::Exploring,
            Input::Asked {
                question: String::new(),
            },
        ),
        (State::NeedsInput, Input::Answer("\n".to_owned())),
        (
            State::AwaitingReview,
            Input::RejectRecording {
                feedback: String::new(),
            },
        ),
    ];
    for (state, input) in inputs {
        // When / Then it's refused
        expect_refused(input, state);
    }
}
