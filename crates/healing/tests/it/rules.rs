//! The checks that need no model, and the grouping of failures.

use crate::support;

use crampet_device::AppState;
use crampet_healing::rules::{Reproduction, classify, reproduction};
use crampet_healing::{Cause, FailureClass, causes};
use crampet_primitives::FlowId;
use crampet_primitives::error::Code;
use support::{APP, crashed, errored, failed, failed_in, passed};

#[test]
fn the_rules_class_a_failure_only_when_it_needs_no_model() {
    // Given a result per rule
    let with_state = |state| {
        let mut result = failed("shop", "s1");
        result.divergence.as_mut().unwrap().app_state = state;
        result
    };
    let mut reported = failed("shop", "s1");
    reported.divergence.as_mut().unwrap().error.code = Code::AppNotRunning;
    let mut errored_not_running = errored("shop");
    errored_not_running.divergence.as_mut().unwrap().app_state = Some(AppState::NotRunning);
    let regression = Some(FailureClass::Regression);
    let environment = Some(FailureClass::Environment);
    let cases = [
        (
            "the app crashed in a step",
            crashed(failed("shop", "s1"), APP),
            regression,
        ),
        (
            "the app crashed on launch",
            crashed(errored("shop"), APP),
            regression,
        ),
        (
            "another process crashed",
            crashed(failed("shop", "s1"), "com.apple.springboard"),
            environment,
        ),
        (
            "the app stopped",
            with_state(Some(AppState::NotRunning)),
            regression,
        ),
        ("the step found no app", reported, regression),
        ("an error result", errored_not_running, environment),
        ("a missing element", failed("shop", "s1"), None),
        ("an unread app state", with_state(None), None),
        (
            "an unknown app state",
            with_state(Some(AppState::Unknown)),
            None,
        ),
        ("a pass", passed("shop"), None),
    ];
    for (name, result, expected) in cases {
        // When classified
        let class = classify(&result, APP);

        // Then only the clear ones have a class
        assert_eq!(class, expected, "{name}");
    }
}

#[test]
fn a_reproduction_compares_the_step_and_the_build() {
    // Given a first failure at `s2`
    let first = failed("shop", "s2").divergence.unwrap();
    let read = |again, same_build| reproduction(&first, &again, same_build);

    // When / Then each second result reads by step and build
    assert_eq!(read(passed("shop"), true), Reproduction::Flaky);
    assert_eq!(read(passed("shop"), false), Reproduction::Resolved);
    assert_eq!(read(failed("shop", "s2"), false), Reproduction::SameFailure);
    assert_eq!(read(failed("shop", "s3"), true), Reproduction::OtherFailure);
    assert_eq!(
        read(failed_in("shop", "auth", "s1/s2"), true),
        Reproduction::OtherFailure
    );
}

#[test]
fn flows_that_fail_at_one_step_of_a_called_flow_are_one_cause() {
    // Given two flows failing in the called `auth`, and one elsewhere
    let results = [
        failed_in("buy", "auth", "s1/s2"),
        failed("shop", "s2"),
        failed_in("cancel", "auth", "s3/s2"),
    ];

    // When / Then the shared step is one cause
    assert_eq!(
        causes(&results),
        [
            Cause {
                flow_id: FlowId::new("auth"),
                step: "s2".into(),
                failed_flow: FlowId::new("buy"),
                also_failing: vec![FlowId::new("cancel")],
            },
            Cause {
                flow_id: FlowId::new("shop"),
                step: "s2".into(),
                failed_flow: FlowId::new("shop"),
                also_failing: Vec::new(),
            },
        ]
    );
}

#[test]
fn passes_errors_and_failures_outside_a_step_leave_nothing_to_heal() {
    // Given no failure at a step
    let results = [passed("a"), errored("b"), failed("c", "")];

    // When / Then there's no cause
    assert_eq!(causes(&results), []);
}
