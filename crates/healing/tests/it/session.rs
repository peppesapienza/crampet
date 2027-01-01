//! The heal session's state machine (docs/03-domain-model.md).

use crate::support;

use std::time::SystemTime;

use crampet_execution::RunResult;
use crampet_healing::rules::Reproduction;
use crampet_healing::session::{Input, State};
use crampet_healing::{
    Cause, FailureClass, HealEvent, HealOutcome, HealSession, Origin, Repair, Triage,
};
use crampet_primitives::error::Code;
use crampet_primitives::{CrampetError, FlowId, ProjectId, RunId, SessionId};
use support::{APP, crashed, errored, failed, flow, insert, passed, rename, repair};

fn origin() -> Origin {
    Origin {
        id: SessionId::new(),
        project_id: ProjectId::new("project"),
        run_id: RunId::new(),
        app_id: APP.to_owned(),
    }
}

fn cause(step: &str) -> Cause {
    Cause {
        flow_id: FlowId::new("shop"),
        step: step.into(),
        failed_flow: FlowId::new("shop"),
        also_failing: vec![FlowId::new("buy")],
    }
}

fn start(result: &RunResult) -> (HealSession, Vec<HealEvent>) {
    HealSession::start(origin(), cause("s1"), result).unwrap()
}

fn handle(session: &mut HealSession, input: Input) -> State {
    session.handle(input).unwrap();
    session.state()
}

fn reproduced(result: RunResult, same_build: bool) -> Input {
    Input::Reproduced {
        result: Box::new(result),
        same_build,
    }
}

fn triaged(class: FailureClass, confidence: f64) -> Input {
    Input::Triaged(Triage::new(class, confidence, "Because").unwrap())
}

fn repaired(repair: Repair) -> Input {
    Input::Healed(HealOutcome::Repaired {
        reason: repair.reason,
        patch: Box::new(repair.patch),
    })
}

fn verification_failed(result: RunResult) -> Input {
    Input::VerificationFailed(Box::new(result))
}

fn error(code: Code) -> CrampetError {
    CrampetError::new(code, "Boom")
}

/// A session that failed at `s1`, reproduced it and awaits its triage.
fn triaging() -> HealSession {
    let (mut session, _) = start(&failed("shop", "s1"));
    handle(&mut session, reproduced(failed("shop", "s1"), true));
    session
}

fn healing() -> HealSession {
    let mut session = triaging();
    handle(&mut session, triaged(FailureClass::Drift, 0.9));
    session
}

fn verifying() -> HealSession {
    let mut session = healing();
    handle(&mut session, repaired(rename(&flow("shop"), "s1")));
    session
}

/// The repair the Healer makes at `step`, on the flow as the session has repaired it.
fn next_repair(session: &HealSession, step: &str) -> Repair {
    let base = session
        .repairs()
        .get(&FlowId::new("shop"))
        .map_or_else(|| flow("shop"), |repair| repair.patch.patched.clone());
    rename(&base, step)
}

#[test]
fn a_repair_that_passes_verification_becomes_a_proposal() {
    // Given a session verifying its repair, with no proposal yet
    let mut session = verifying();
    assert_eq!(session.proposal(0.1, SystemTime::UNIX_EPOCH), None);

    // When it's verified
    assert_eq!(
        handle(&mut session, Input::Verified { runs: 3 }),
        State::Proposed
    );

    // Then the proposal carries the repair and its evidence
    let proposal = session.proposal(0.1, SystemTime::UNIX_EPOCH).unwrap();
    assert_eq!(proposal.id, session.origin().id);
    assert_eq!(proposal.flow_id, FlowId::new("shop"));
    assert_eq!(proposal.also_failing, [FlowId::new("buy")]);
    assert_eq!(proposal.repairs.iter().count(), 1);
    assert_eq!(proposal.verification_runs, 3);
}

#[test]
fn a_crash_ends_the_session_at_once() {
    // When a session starts on a crash
    let (session, events) = start(&crashed(failed("shop", "s1"), APP));

    // Then it's a suspected regression, with no agent asked
    assert_eq!(session.state(), State::SuspectedRegression);
    assert_eq!(session.class(), Some(FailureClass::Regression));
    assert_eq!(
        events[1..],
        [
            HealEvent::Classified(FailureClass::Regression),
            HealEvent::StateChanged(State::SuspectedRegression),
        ]
    );
}

#[test]
fn only_a_failure_starts_an_open_session() {
    // When a session starts on an error, and on a pass
    let (errored, _) = start(&errored("shop"));
    let refused = HealSession::start(origin(), cause("s1"), &passed("shop")).unwrap_err();

    // Then the error ends it as the environment's, and the pass is refused
    assert_eq!(errored.state(), State::EnvironmentIssue);
    assert_eq!(refused.code, Code::InvalidArguments);
}

#[test]
fn a_promoted_fallback_is_proposed_with_no_triage_and_no_verification() {
    // When a fallback is promoted
    let (session, events) =
        HealSession::promotion(origin(), cause("s1"), rename(&flow("shop"), "s1"));

    // Then it's proposed at once
    assert_eq!(session.state(), State::Proposed);
    assert_eq!(events.len(), 3);
    let proposal = session.proposal(0.0, SystemTime::UNIX_EPOCH).unwrap();
    assert_eq!(proposal.triage, None);
    assert_eq!(proposal.verification_runs, 0);
}

#[test]
fn a_reproduction_that_doesnt_fail_again_ends_the_session() {
    // Given each second result
    let cases = [
        (
            "passes on the same build",
            passed("shop"),
            true,
            State::Flaky,
        ),
        (
            "passes on a new build",
            passed("shop"),
            false,
            State::Resolved,
        ),
        (
            "crashes",
            crashed(failed("shop", "s1"), APP),
            true,
            State::SuspectedRegression,
        ),
        ("can't run", errored("shop"), true, State::EnvironmentIssue),
    ];
    for (name, result, same_build, expected) in cases {
        let (mut session, _) = start(&failed("shop", "s1"));

        // When it's reproduced
        let state = handle(&mut session, reproduced(result, same_build));

        // Then the session ends there
        assert_eq!(state, expected, "{name}");
    }
}

#[test]
fn a_reproduction_that_fails_elsewhere_triages_the_new_failure() {
    // Given a failure at `s1`
    let (mut session, _) = start(&failed("shop", "s1"));

    // When it fails at `s2` instead
    let events = session
        .handle(reproduced(failed("shop", "s2"), true))
        .unwrap();

    // Then the new failure is triaged
    assert_eq!(events[0], HealEvent::Reproduced(Reproduction::OtherFailure));
    assert_eq!(session.state(), State::Triaging);
    assert_eq!(session.divergence().unwrap().path.raw_value(), "s2");
}

#[test]
fn only_a_sure_drift_is_healed() {
    // Given a session in triage
    let end = |class, confidence| handle(&mut triaging(), triaged(class, confidence));

    // When / Then each class and confidence leads to its state
    assert_eq!(end(FailureClass::Drift, 0.7), State::Healing);
    assert_eq!(end(FailureClass::Drift, 0.69), State::NeedsHuman);
    assert_eq!(
        end(FailureClass::Regression, 0.9),
        State::SuspectedRegression
    );
    assert_eq!(end(FailureClass::Regression, 0.5), State::NeedsHuman);
    assert_eq!(end(FailureClass::Environment, 0.9), State::EnvironmentIssue);
    assert_eq!(end(FailureClass::Flaky, 0.9), State::NeedsHuman);
    assert_eq!(end(FailureClass::Unknown, 0.9), State::NeedsHuman);
}

#[test]
fn an_unreachable_intent_is_a_suspected_regression() {
    // Given a Healer that found no way
    let outcome = HealOutcome::Unreachable {
        tried: "Looked on every tab".to_owned(),
    };

    // When / Then it's a suspected regression
    assert_eq!(
        handle(&mut healing(), Input::Healed(outcome)),
        State::SuspectedRegression
    );
}

#[test]
fn an_agent_that_gives_no_answer_needs_a_person() {
    // Given a session waiting on an agent
    for mut session in [triaging(), healing()] {
        // When the agent fails
        let input = Input::AgentFailed(error(Code::BudgetExceeded));

        // Then a person is needed
        assert_eq!(handle(&mut session, input), State::NeedsHuman);
    }
}

#[test]
fn a_patch_of_another_flow_is_refused() {
    // Given a session healing `shop`
    let mut session = healing();
    let before = session.clone();

    // When the patch is of `auth`
    let refused = session
        .handle(repaired(rename(&flow("auth"), "s1")))
        .unwrap_err();

    // Then it's refused and nothing changes
    assert_eq!(refused.code, Code::InvalidArguments);
    assert_eq!(session, before);
}

#[test]
fn a_repair_that_fails_at_its_step_is_dropped_and_tried_once_more() {
    // Given a repair being verified
    let mut session = verifying();

    // When / Then it fails at the same step: dropped, and the Healer is told why
    assert_eq!(
        handle(&mut session, verification_failed(failed("shop", "s1"))),
        State::Healing
    );
    assert!(session.repairs().is_empty());
    assert_eq!(session.retry().unwrap().message, "Nothing at s1");

    // And a second repair that fails there too needs a person
    handle(&mut session, repaired(rename(&flow("shop"), "s1")));
    assert_eq!(
        handle(&mut session, verification_failed(failed("shop", "s1"))),
        State::NeedsHuman
    );
}

#[test]
fn a_failing_inserted_step_is_the_repairs_failure() {
    // Given a repair that inserts a step
    let mut session = healing();
    handle(&mut session, repaired(insert(&flow("shop"), "s0", "s1")));

    // When / Then that step failing drops the repair
    assert_eq!(
        handle(&mut session, verification_failed(failed("shop", "s0"))),
        State::Healing
    );
    assert!(session.repairs().is_empty());
}

#[test]
fn a_repair_stands_when_the_flow_gets_further_and_the_two_become_one() {
    // Given a repair being verified
    let mut session = verifying();

    // When the flow gets further, to `s3`, which is repaired too
    assert_eq!(
        handle(&mut session, verification_failed(failed("shop", "s3"))),
        State::Triaging
    );
    assert_eq!(session.triage(), None);
    handle(&mut session, triaged(FailureClass::Drift, 0.8));
    assert_eq!(session.retry(), None);
    let second = next_repair(&session, "s3");
    handle(&mut session, repaired(second));
    handle(&mut session, Input::Verified { runs: 3 });

    // Then the proposal has both in one patch of the flow
    let proposal = session.proposal(0.2, SystemTime::UNIX_EPOCH).unwrap();
    let [repair] = proposal.repairs.iter().collect::<Vec<_>>()[..] else {
        panic!("One flow, one repair");
    };
    assert_eq!(repair.patch.base, flow("shop"));
    assert_eq!(repair.patch.patch.operations.len(), 2);
    assert_eq!(proposal.triage.unwrap().confidence(), 0.8);
}

#[test]
fn a_second_repair_that_makes_the_patch_too_large_needs_a_person() {
    // Given a first repair using every operation
    let mut session = healing();
    let insert = |id: &str| {
        format!(
            r#"{{"op":"add","path":"/steps/-","value":{{"id":"{id}","intent":"Go","tapOn":{{"selector":{{"id":"next"}}}}}}}}"#
        )
    };
    let five = format!("[{}]", ["a", "b", "c", "d", "e"].map(insert).join(","));
    handle(&mut session, repaired(repair(&flow("shop"), &five)));
    handle(&mut session, verification_failed(failed("shop", "s3")));
    handle(&mut session, triaged(FailureClass::Drift, 0.9));

    // When another step needs one
    let second = next_repair(&session, "s3");

    // Then a person is needed
    assert_eq!(handle(&mut session, repaired(second)), State::NeedsHuman);
}

#[test]
fn a_session_repairs_at_most_three_steps() {
    // Given three repaired steps
    let mut session = verifying();
    for (repaired_step, next) in [("s2", "s2"), ("s3", "s3")] {
        handle(&mut session, verification_failed(failed("shop", next)));
        handle(&mut session, triaged(FailureClass::Drift, 0.9));
        let repair = next_repair(&session, repaired_step);
        handle(&mut session, repaired(repair));
    }

    // When / Then a fourth failure needs a person
    assert_eq!(
        handle(&mut session, verification_failed(failed("shop", "s4"))),
        State::NeedsHuman
    );
}

#[test]
fn verification_ends_on_a_crash_or_a_broken_device() {
    // When / Then an error is the environment's
    assert_eq!(
        handle(&mut verifying(), verification_failed(errored("shop"))),
        State::EnvironmentIssue
    );

    // And a crash a suspected regression
    assert_eq!(
        handle(
            &mut verifying(),
            verification_failed(crashed(failed("shop", "s2"), APP))
        ),
        State::SuspectedRegression
    );
}

#[test]
fn any_open_session_can_fail_be_cancelled_or_lose_its_device() {
    // Given a session in each open state
    let (reproducing, _) = start(&failed("shop", "s1"));
    for open in [reproducing, triaging(), healing(), verifying()] {
        // When it's ended from outside
        let end = |input| handle(&mut open.clone(), input);

        // Then it ends as told
        assert_eq!(end(Input::Fail(error(Code::Internal))), State::Failed);
        assert_eq!(end(Input::Cancel), State::Cancelled);
        assert_eq!(
            end(Input::EnvironmentFailed(error(Code::DriverUnavailable))),
            State::EnvironmentIssue
        );
    }
}

#[test]
fn an_ended_session_takes_nothing() {
    // Given an ended session
    let (mut session, _) = start(&errored("shop"));

    // When cancelled
    let refused = session.handle(Input::Cancel).unwrap_err();

    // Then it says why it can't be
    assert_eq!(
        refused.message,
        "Can't cancel while the heal session is environmentIssue"
    );
}

#[test]
fn an_open_session_refuses_what_its_state_doesnt_take() {
    // Given every open state and the input each takes
    let (reproducing, _) = start(&failed("shop", "s1"));
    let inputs = [
        (State::Reproducing, reproduced(passed("shop"), true)),
        (State::Triaging, triaged(FailureClass::Drift, 0.9)),
        (State::Healing, repaired(rename(&flow("shop"), "s1"))),
        (State::Verifying, Input::Verified { runs: 3 }),
    ];
    for open in [reproducing, triaging(), healing(), verifying()] {
        for (state, input) in &inputs {
            if *state == open.state() {
                continue;
            }

            // When it gets another state's input
            let mut session = open.clone();
            let refused = session.handle(input.clone()).unwrap_err();

            // Then it's refused and nothing changes
            assert_eq!(refused.code, Code::InvalidArguments);
            assert_eq!(session, open);
        }
    }
}
