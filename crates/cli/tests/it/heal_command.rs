//! `crampet heal`, `crampet proposals` and what healing does to a run's exit code.

use std::path::Path;
use std::time::SystemTime;

use crampet_cli::commands::heal::{Ended, HealCommand, Healed, heal_exit_code, run_exit_code};
use crampet_cli::commands::proposals::{ProposalsAction, ProposalsCommand};
use crampet_cli::heal_report::HealReport;
use crampet_cli::help::UsageError;
use crampet_device::DeviceId;
use crampet_engine::session_event::{HealClass, HealState, SessionEntry, SessionEvent};
use crampet_primitives::error::Code;
use crampet_primitives::{CrampetError, RunId, SessionId};

const ID: &str = "434520FE-6536-47E8-BAEF-84D1A8A00F6D";

fn heal(args: &[&str]) -> Result<HealCommand, UsageError> {
    let (spec, parsed) = crate::support::parsed("crampet heal", args)?;
    HealCommand::new(spec, &parsed)
}

fn proposals(name: &str, args: &[&str]) -> Result<ProposalsCommand, UsageError> {
    let (spec, parsed) = crate::support::parsed(name, args)?;
    ProposalsCommand::new(spec, &parsed)
}

#[test]
fn heal_takes_a_run_and_what_the_run_did_not_keep() {
    // Given a run id, a variable and a device
    let arguments = [ID, "--var", "QUERY=shoes", "--device-id", "SIM"];

    // When they're parsed
    let command = heal(&arguments).unwrap();

    // Then the command carries all three
    assert_eq!(command.run, RunId::parse(ID).unwrap());
    assert_eq!(command.variables[0].name, "QUERY");
    assert_eq!(command.device, Some(DeviceId::new("SIM")));
}

#[test]
fn each_proposals_command_takes_a_proposal_but_list() {
    // Given a proposal's id
    let id = SessionId::parse(ID).unwrap();
    for (name, arguments, action) in [
        ("crampet proposals list", &[][..], ProposalsAction::List),
        (
            "crampet proposals show",
            &[ID][..],
            ProposalsAction::Show(id),
        ),
        (
            "crampet proposals accept",
            &[ID][..],
            ProposalsAction::Accept(id),
        ),
        (
            "crampet proposals reject",
            &[ID][..],
            ProposalsAction::Reject(id),
        ),
    ] {
        // When the command is parsed
        let command = proposals(name, arguments).unwrap();

        // Then it does that to the proposal
        assert_eq!(command.action, action, "{name}");
    }
}

#[test]
fn a_command_without_a_whole_id_is_refused() {
    // Given no id, or part of one
    for arguments in [&[][..], &["last"], &["4345"]] {
        for name in [
            "crampet proposals show",
            "crampet proposals accept",
            "crampet proposals reject",
        ] {
            // When / Then the proposals command is refused
            assert!(proposals(name, arguments).is_err(), "{name} {arguments:?}");
        }
        // When / Then so is heal
        assert!(heal(arguments).is_err(), "{arguments:?}");
    }
}

fn healed(states: &[HealState]) -> Healed {
    Healed {
        ended: states
            .iter()
            .map(|state| Ended {
                id: SessionId::new(),
                state: *state,
                has_unverified_flows: false,
            })
            .collect(),
        ..Healed::default()
    }
}

#[test]
fn a_run_exits_3_only_when_repairs_or_promotions_were_applied_for_all_it_would_fail_for() {
    // Given the run's own code, its failures, those repaired and the promotions applied
    for (name, (code, failures, repaired, promoted), expected) in [
        ("every failure repaired", (1, 2, 2, 0), 3),
        ("one failure left", (1, 2, 1, 0), 1),
        ("a promotion doesn't stand for a repair", (1, 2, 1, 1), 1),
        ("a failed run with nothing counted", (1, 0, 0, 0), 1),
        ("an error stays an error", (2, 1, 1, 0), 2),
        ("a passing run", (0, 0, 0, 0), 0),
        ("a passing run with a promotion", (0, 0, 0, 1), 3),
    ] {
        // When the exit code is chosen
        let exit = run_exit_code(code, failures, repaired, promoted);

        // Then it's 3 only for a fully repaired or promoted run
        assert_eq!(exit, expected, "{name}");
    }
}

#[test]
fn heal_exits_by_what_came_of_each_failure() {
    // Given the ways healing a run's failures can end
    let skipped = Healed {
        no_agent: Some(CrampetError::new(Code::AgentBackendUnavailable, "No login")),
        ..Healed::default()
    };
    let stopped = Healed {
        interrupted: true,
        ..healed(&[HealState::Cancelled])
    };
    for (name, ended, failures, applied, expected) in [
        (
            "nothing left to a person",
            healed(&[HealState::Proposed, HealState::Flaky]),
            2,
            0,
            0,
        ),
        (
            "the repair applied",
            healed(&[HealState::Proposed]),
            1,
            1,
            3,
        ),
        ("needs a person", healed(&[HealState::NeedsHuman]), 1, 0, 1),
        ("no agent", skipped, 1, 0, 2),
        ("interrupted", stopped, 1, 0, 130),
    ] {
        // When the exit code is chosen
        let exit = heal_exit_code(&ended, failures, applied);

        // Then it says what came of them
        assert_eq!(exit, expected, "{name}");
    }
}

#[test]
fn a_repair_of_a_cause_that_failed_other_flows_never_counts_towards_3() {
    // Given two applied repairs, one leaving flows unverified
    let mut healed = healed(&[HealState::Proposed, HealState::Proposed]);
    healed.ended[1].has_unverified_flows = true;
    let applied: Vec<SessionId> = healed.proposed().collect();

    // When the repairs seen passing are counted
    let repaired = healed.seen_passing(&applied);

    // Then only the verified one counts, so the run still fails
    assert_eq!(repaired, 1);
    assert_eq!(run_exit_code(1, 2, repaired, 0), 1);
    assert_eq!(heal_exit_code(&healed, 2, repaired), 0);
}

/// The lines of a session of `events`, then of its outcome.
fn report(events: Vec<SessionEvent>) -> (Vec<String>, Vec<String>) {
    let mut report = HealReport::default();
    let started = SessionEvent::HealStarted {
        project_id: "p".into(),
        run_id: RunId::new(),
        flow_id: "auth.sign-in".into(),
        step: "s2".to_owned(),
        failed_flow_id: "auth.sign-in".into(),
        also_failing: vec!["settings.open".into()],
    };
    let lines = std::iter::once(started)
        .chain(events)
        .flat_map(|event| {
            report.record(&SessionEntry {
                seq: 1,
                at: SystemTime::UNIX_EPOCH,
                event,
            })
        })
        .collect();
    let id = SessionId::parse(ID).unwrap();
    (lines, report.outcome(&id, 0.125, Path::new("/tmp/heal")))
}

fn state(state: HealState) -> SessionEvent {
    SessionEvent::HealStateChanged { state, error: None }
}

#[test]
fn a_proposed_repair_says_why_what_it_cost_and_how_to_read_it() {
    // Given a heal that ends in a proposal
    let events = vec![
        state(HealState::Reproducing),
        SessionEvent::HealTriaged {
            class: HealClass::Drift,
            confidence: 0.9,
            rationale: "The button was renamed".to_owned(),
        },
        SessionEvent::HealRepaired {
            base: flow_text(),
            patched: flow_text(),
            reason: "Tap Continue".to_owned(),
        },
        state(HealState::Proposed),
    ];

    // When it's reported
    let (lines, outcome) = report(events);

    // Then the progress and the outcome show
    assert_eq!(
        lines,
        [
            "",
            "Healing auth.sign-in at s2…",
            "  Running the flow again…"
        ]
    );
    assert_eq!(
        outcome,
        [
            "✓ auth.sign-in at s2: repair proposed ($0.12)".to_owned(),
            "  Tap Continue".to_owned(),
            "  also failing, not run with the repair, so run again: settings.open".to_owned(),
            format!("  crampet proposals show {ID}"),
        ]
    );
}

#[test]
fn a_heal_without_a_repair_gives_its_reason_and_its_log() {
    // Given a heal that needs a person
    let events = vec![
        SessionEvent::HealNeedsHuman {
            reason: "The journey changed".to_owned(),
        },
        state(HealState::NeedsHuman),
    ];

    // When it's reported
    let (_, outcome) = report(events);

    // Then the outcome gives the reason and the log
    assert_eq!(outcome[0], "✗ auth.sign-in at s2: needs a person ($0.12)");
    assert_eq!(outcome[1], "  The journey changed");
    assert_eq!(outcome[2], "  also failing: settings.open");
    assert!(outcome.last().unwrap().starts_with("  Session: "));
}

fn flow_text() -> crampet_engine::session_event::FlowText {
    crampet_engine::session_event::FlowText {
        id: "auth.sign-in".into(),
        text: String::new(),
    }
}
