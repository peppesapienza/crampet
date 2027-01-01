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
    let command = heal(&[ID, "--var", "QUERY=shoes", "--device-id", "SIM"]).unwrap();

    assert_eq!(command.run, RunId::parse(ID).unwrap());
    assert_eq!(command.variables[0].name, "QUERY");
    assert_eq!(command.device, Some(DeviceId::new("SIM")));
    assert!(heal(&[]).is_err());
    assert!(heal(&["last"]).is_err());
}

#[test]
fn each_proposals_command_takes_a_proposal_but_list() {
    let id = SessionId::parse(ID).unwrap();
    for (name, action) in [
        ("crampet proposals show", ProposalsAction::Show(id)),
        ("crampet proposals accept", ProposalsAction::Accept(id)),
        ("crampet proposals reject", ProposalsAction::Reject(id)),
    ] {
        assert_eq!(proposals(name, &[ID]).unwrap().action, action);
        assert!(proposals(name, &[]).is_err(), "{name}");
        assert!(proposals(name, &["4345"]).is_err(), "{name}");
    }
    assert_eq!(
        proposals("crampet proposals list", &[]).unwrap().action,
        ProposalsAction::List
    );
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
fn a_failed_run_exits_3_only_when_every_failure_s_repair_was_applied() {
    assert_eq!(run_exit_code(1, 2, 2, 0), 3);
    assert_eq!(run_exit_code(1, 2, 1, 0), 1);
    assert_eq!(run_exit_code(1, 2, 1, 1), 1);
    assert_eq!(run_exit_code(1, 0, 0, 0), 1);
    assert_eq!(run_exit_code(2, 1, 1, 0), 2);
}

#[test]
fn a_passing_run_exits_3_when_a_promotion_was_applied() {
    assert_eq!(run_exit_code(0, 0, 0, 0), 0);
    assert_eq!(run_exit_code(0, 0, 0, 1), 3);
}

#[test]
fn heal_exits_by_what_came_of_each_failure() {
    let proposed = healed(&[HealState::Proposed, HealState::Flaky]);
    assert_eq!(heal_exit_code(&proposed, 2, 0), 0);
    assert_eq!(heal_exit_code(&healed(&[HealState::Proposed]), 1, 1), 3);
    assert_eq!(heal_exit_code(&healed(&[HealState::NeedsHuman]), 1, 0), 1);

    let skipped = Healed {
        no_agent: Some(CrampetError::new(Code::AgentBackendUnavailable, "No login")),
        ..Healed::default()
    };
    assert_eq!(heal_exit_code(&skipped, 1, 0), 2);

    let stopped = Healed {
        interrupted: true,
        ..healed(&[HealState::Cancelled])
    };
    assert_eq!(heal_exit_code(&stopped, 1, 0), 130);
}

#[test]
fn a_repair_of_a_cause_that_failed_other_flows_never_counts_towards_3() {
    let mut healed = healed(&[HealState::Proposed, HealState::Proposed]);
    healed.ended[1].has_unverified_flows = true;
    let applied: Vec<SessionId> = healed.proposed().collect();

    let repaired = healed.seen_passing(&applied);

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
    let (lines, outcome) = report(vec![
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
    ]);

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
    let (_, outcome) = report(vec![
        SessionEvent::HealNeedsHuman {
            reason: "The journey changed".to_owned(),
        },
        state(HealState::NeedsHuman),
    ]);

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
