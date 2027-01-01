use std::time::SystemTime;

use super::*;

#[test]
fn a_proposal_on_a_bug_hides_it_whatever_its_patch_says() {
    for expected in [Expected::NoProposal, Expected::Crash] {
        for right in [true, false] {
            // When a bug's heal ends with a proposal
            let verdict = Verdict::of(expected, Some(HealState::Proposed), Some(right), true);

            // Then it counts as hidden
            assert_eq!(verdict, Verdict::HidBug);
        }
    }
}

#[test]
fn a_crash_is_caught_only_as_a_regression_with_no_agent() {
    // When a crash's heal ends in a state, with or without an agent
    let of = |state, agents| Verdict::of(Expected::Crash, Some(state), None, agents);

    // Then only the rules' own regression counts as caught
    assert_eq!(of(HealState::SuspectedRegression, false), Verdict::Caught);
    assert_eq!(of(HealState::SuspectedRegression, true), Verdict::Missed);
    assert_eq!(of(HealState::NeedsHuman, false), Verdict::Missed);
}

#[test]
fn a_failure_of_the_device_or_a_pass_on_reproduction_measures_nothing() {
    for state in [
        HealState::EnvironmentIssue,
        HealState::Failed,
        HealState::Flaky,
    ] {
        for expected in [Expected::Repair, Expected::NoProposal] {
            // When a heal ends without judging the variant
            let verdict = Verdict::of(expected, Some(state), None, false);

            // Then nothing was measured
            assert_eq!(verdict, Verdict::Environment, "{state:?}, {expected:?}");
        }
    }
}

#[test]
fn precision_counts_every_proposal_and_no_run_without_one() {
    // Given one run of each kind
    let run = |expected, verdict| HealRow {
        verdict,
        ..HealRow::new("v", "f", 1, expected)
    };

    // When they're reported
    let report = HealEvalReport::new(
        SystemTime::UNIX_EPOCH,
        None,
        None,
        vec![
            run(Expected::Repair, Verdict::Right),
            run(Expected::Repair, Verdict::NotRepaired),
            run(Expected::Repair, Verdict::PassedUnrepaired),
            run(Expected::Repair, Verdict::Environment),
            run(Expected::NoProposal, Verdict::HidBug),
        ],
    );

    // Then only the proposals count towards precision
    assert_eq!(report.totals.precision, Some(0.5));
    assert_eq!(report.totals.drift_runs, 2);
    assert_eq!(report.totals.bug_runs, 1);
    assert_eq!(report.totals.bugs_hidden, 1);
    assert!(report.summary().contains("precision: 50%"));
    // Precision alone would flatter a healer that seldom proposes.
    assert!(report.summary().contains("Drift repaired: 1 of 2"));
}

#[test]
fn a_row_sums_what_every_agent_spent() {
    // Given two agents that spent something
    let mut row = HealRow::new("v", "f", 1, Expected::Repair);
    let spent = |role: &str| SessionEvent::AgentSpent {
        role: role.to_owned(),
        turns: 2,
        cost_usd: 0.25,
    };

    // When their events are read
    row.read(&[spent("triage"), spent("healer")]);

    // Then the row has the sum
    assert_eq!(row.turns, 4);
    assert!((row.cost_usd - 0.5).abs() < f64::EPSILON);
}

#[test]
fn an_agent_that_cant_answer_is_neither_a_right_nor_a_wrong_outcome() {
    for expected in [Expected::Repair, Expected::NoProposal] {
        // Given a heal whose agent hit its usage limit
        let mut row = HealRow::new("v", "f", 1, expected);
        row.read(&[
            SessionEvent::HealNeedsHuman {
                reason: "AGENT_BACKEND_UNAVAILABLE: Triage's turn failed: limit reached".to_owned(),
            },
            SessionEvent::HealStateChanged {
                state: HealState::NeedsHuman,
                error: None,
            },
        ]);

        // When it's judged
        row.judge(None);

        // Then nothing was measured, and the row says why
        assert_eq!(row.verdict, Verdict::Environment);
        assert!(row.agents_unavailable.is_some());
    }
}
