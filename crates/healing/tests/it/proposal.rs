//! Proposals: their file, their status and the policy that may apply them.

use crate::support;

use std::collections::{BTreeSet, HashMap};
use std::time::{Duration, SystemTime};

use crampet_healing::heal_patch::Change;
use crampet_healing::{
    Decision, FailureClass, HealPolicy, HealProposal, ProposalStatus, Repairs, Triage,
};
use crampet_primitives::{FlowId, ProjectId, RunId, SessionId};
use support::{flow, rename};

fn proposal() -> HealProposal {
    let repairs = Repairs::try_from(vec![
        rename(&flow("auth"), "s1"),
        rename(&flow("shop"), "s2"),
    ])
    .unwrap();
    HealProposal {
        id: SessionId::new(),
        project_id: ProjectId::new("project"),
        run_id: RunId::new(),
        flow_id: FlowId::new("shop"),
        also_failing: vec![FlowId::new("buy")],
        triage: Some(Triage::new(FailureClass::Drift, 0.95, "Renamed").unwrap()),
        repairs,
        verification_runs: 3,
        cost_usd: 0.25,
        created_at: SystemTime::UNIX_EPOCH + Duration::from_hours(500_000),
    }
}

fn texts(ids: &[&str]) -> HashMap<FlowId, String> {
    ids.iter()
        .map(|id| (FlowId::new(*id), flow(id).yaml()))
        .collect()
}

#[test]
fn a_proposal_reads_back_as_it_was_written() {
    // Given a proposal
    let written = proposal();

    // When written as JSON
    let json = serde_json::to_string(&written).unwrap();

    // Then it reads back the same
    assert_eq!(
        serde_json::from_str::<HealProposal>(&json).unwrap(),
        written
    );
}

#[test]
fn a_stored_proposal_that_breaks_an_invariant_isnt_read() {
    // Given a stored proposal, and a way to break it
    let good = serde_json::to_value(proposal()).unwrap();
    let broken = |change: fn(&mut serde_json::Value)| {
        let mut json = good.clone();
        change(&mut json);
        serde_json::from_value::<HealProposal>(json)
            .unwrap_err()
            .to_string()
    };

    // When / Then one that removes a step is refused
    let removes = broken(|json| {
        json["repairs"][0]["patch"] =
            serde_json::json!([{"op": "remove", "path": "/steps/{id=s1}"}]);
    });
    assert!(removes.contains("removes step `s1`"), "{removes}");

    // And one with two repairs of a flow
    let repeated = broken(|json| json["repairs"][1] = json["repairs"][0].clone());
    assert!(repeated.contains("Two repairs"), "{repeated}");

    // And one with no repair
    let empty = broken(|json| json["repairs"] = serde_json::json!([]));
    assert!(empty.contains("needs a repair"), "{empty}");

    // And one with an impossible confidence
    let unsure = broken(|json| json["triage"]["confidence"] = serde_json::json!(1.5));
    assert!(unsure.contains("from 0 to 1"), "{unsure}");
}

#[test]
fn a_pending_proposal_is_superseded_once_one_of_its_files_changes() {
    // Given a proposal over the files as they are
    let proposal = proposal();
    let mut current = texts(&["auth", "shop"]);

    // When / Then it's pending
    assert_eq!(proposal.status(None, &current), ProposalStatus::Pending);

    // And a changed file supersedes it
    current.insert(FlowId::new("auth"), flow("other").yaml());
    assert_eq!(proposal.status(None, &current), ProposalStatus::Superseded);

    // And so does a missing one
    assert_eq!(
        proposal.status(None, &texts(&["shop"])),
        ProposalStatus::Superseded
    );
}

#[test]
fn a_decision_stands_after_the_files_change() {
    // Given a proposal whose files are gone
    let proposal = proposal();
    let status = |decision| proposal.status(Some(decision), &HashMap::new());

    // When / Then each decision is still its status
    assert_eq!(status(Decision::Accepted), ProposalStatus::Accepted);
    assert_eq!(status(Decision::Rejected), ProposalStatus::Rejected);
    assert_eq!(status(Decision::AutoApplied), ProposalStatus::AutoApplied);
}

#[test]
fn the_policy_allows_a_proposal_only_within_all_its_limits() {
    // Given a policy the proposal just fits
    let policy = HealPolicy {
        max_operations: 2,
        allowed_changes: BTreeSet::from([Change::Selector]),
        min_confidence: 0.9,
    };

    // When / Then it's allowed
    assert!(policy.allows(&proposal()));

    // And each limit, tightened, refuses it
    let allows = |change: fn(&mut HealPolicy)| {
        let mut stricter = policy.clone();
        change(&mut stricter);
        stricter.allows(&proposal())
    };
    assert!(!allows(|policy| policy.max_operations = 1));
    assert!(!allows(
        |policy| policy.allowed_changes = BTreeSet::from([Change::Fallback])
    ));
    assert!(!allows(|policy| policy.min_confidence = 0.99));

    // And with no triage there's no confidence to fall short of
    let promoted = HealProposal {
        triage: None,
        ..proposal()
    };
    let surest = HealPolicy {
        min_confidence: 1.0,
        ..policy
    };
    assert!(surest.allows(&promoted));
}

#[test]
fn a_triage_refuses_a_confidence_outside_0_to_1() {
    // Given confidences out of range
    for confidence in [-0.1, 1.1, f64::NAN] {
        // When / Then no triage is made
        assert!(Triage::new(FailureClass::Drift, confidence, "").is_err());
    }
}
