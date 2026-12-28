//! The checks that need no model, and the grouping of failures.

mod support;

use crampet_device::AppState;
use crampet_healing::rules::{Reproduction, classify, reproduction};
use crampet_healing::{Cause, FailureClass, causes};
use crampet_primitives::FlowId;
use crampet_primitives::error::Code;
use support::{APP, crashed, errored, failed, failed_in, passed};

#[test]
fn a_crash_of_the_app_is_a_regression_wherever_the_run_stopped() {
    let in_a_step = crashed(failed("shop", "s1"), APP);
    let on_launch = crashed(errored("shop"), APP);

    assert_eq!(classify(&in_a_step, APP), Some(FailureClass::Regression));
    assert_eq!(classify(&on_launch, APP), Some(FailureClass::Regression));
}

#[test]
fn a_crash_of_another_process_is_the_environments() {
    let result = crashed(failed("shop", "s1"), "com.apple.springboard");

    assert_eq!(classify(&result, APP), Some(FailureClass::Environment));
}

#[test]
fn a_failed_flow_whose_app_stopped_is_a_regression() {
    let mut not_running = failed("shop", "s1");
    not_running.divergence.as_mut().unwrap().app_state = Some(AppState::NotRunning);
    let mut reported = failed("shop", "s1");
    reported.divergence.as_mut().unwrap().error.code = Code::AppNotRunning;

    assert_eq!(classify(&not_running, APP), Some(FailureClass::Regression));
    assert_eq!(classify(&reported, APP), Some(FailureClass::Regression));
}

#[test]
fn an_error_result_is_the_environments() {
    let mut result = errored("shop");
    result.divergence.as_mut().unwrap().app_state = Some(AppState::NotRunning);

    assert_eq!(classify(&result, APP), Some(FailureClass::Environment));
}

#[test]
fn the_rules_dont_class_a_missing_element_or_a_pass() {
    assert_eq!(classify(&failed("shop", "s1"), APP), None);
    assert_eq!(classify(&passed("shop"), APP), None);
}

#[test]
fn a_reproduction_compares_the_step_and_the_build() {
    let first = failed("shop", "s2").divergence.unwrap();
    let read = |again, same_build| reproduction(&first, &again, same_build);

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
    let results = [
        failed_in("buy", "auth", "s1/s2"),
        failed("shop", "s2"),
        failed_in("cancel", "auth", "s3/s2"),
    ];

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
    let results = [passed("a"), errored("b"), failed("c", "")];

    assert_eq!(causes(&results), []);
}

#[test]
fn an_app_in_an_unknown_state_hasnt_crashed() {
    for state in [None, Some(AppState::Unknown)] {
        let mut result = failed("shop", "s1");
        result.divergence.as_mut().unwrap().app_state = state;

        assert_eq!(classify(&result, APP), None);
    }
}

#[test]
fn six_flows_that_fail_at_one_step_give_one_cause_listing_the_other_five() {
    let results =
        ["a", "b", "c", "d", "e", "f"].map(|flow| failed_in(flow, "auth.sign-in", "s1/s3"));

    let causes = causes(&results);

    let [cause] = &causes[..] else {
        panic!("One cause, not {}", causes.len());
    };
    assert_eq!(cause.failed_flow, FlowId::new("a"));
    assert_eq!(
        cause.also_failing,
        ["b", "c", "d", "e", "f"].map(FlowId::new)
    );
}
