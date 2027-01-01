//! Promoting the fallbacks a run passed through: a proposal with no agent, listed and decided like
//! any heal's. Recorded in the store, as on a live platform.

mod support;

#[path = "support/heal.rs"]
mod heal;

use std::fmt::Write as _;
use std::fs;

use crampet_engine::session_event::{HealState, SessionEvent};
use crampet_engine::{ProposalStatus, RunRequest};
use crampet_primitives::{FlowId, RunId, SessionId};
use heal::Heals;
use support::collect;
use support::runs::on_sim_1;

/// A flow that taps each button by an id the app no longer has, and then by the one it has.
fn drifting(id: &str, buttons: &[(&str, &str)]) -> String {
    let mut steps = String::new();
    for (index, (old, new)) in buttons.iter().enumerate() {
        let number = index + 1;
        let _ = write!(
            steps,
            "  - id: s{number}
    intent: Tap {new}
    tapOn:
      selector: {{ id: \"{old}\" }}
      fallbacks: [{{ id: \"{new}\" }}]
    timeoutMs: 200
"
        );
    }
    format!("crampet: 0\nid: {id}\nname: {id}\nintent: Check {id}\nsteps:\n{steps}")
}

fn calling(id: &str, called: &str) -> String {
    format!(
        "crampet: 0\nid: {id}\nname: {id}\nintent: Check {id}\nsteps:\n  - id: s1\n    \
         intent: Call {called}\n    runFlow: {{ ref: {called} }}\n"
    )
}

/// One flow, `a.open`, whose only step passes through its fallback.
async fn renamed() -> Heals {
    Heals::new(
        &[("a.open", drifting("a.open", &[("old", "new")]))],
        &["new"],
    )
    .await
}

/// Runs the flows `ids` to the end.
async fn run(heals: &Heals, ids: &[&str]) -> RunId {
    let request = RunRequest {
        flows: ids.iter().map(|id| (*id).into()).collect(),
        ..on_sim_1()
    };
    let run = heals
        .engine
        .start_run(&heals.project, request)
        .await
        .unwrap();
    collect(heals.engine.events(&run.session, 1).await).await;
    run.run
}

async fn promoted(heals: &Heals, run: &RunId) -> Vec<SessionId> {
    heals
        .engine
        .promote_fallbacks(&heals.project, run)
        .await
        .unwrap()
}

#[tokio::test]
async fn a_passed_fallback_is_a_proposal_that_needs_no_agent_and_can_be_accepted() {
    let heals = renamed().await;
    let first = run(&heals, &["a.open"]).await;

    let ids = promoted(&heals, &first).await;

    let [id] = ids[..] else {
        panic!("one proposal: {ids:?}")
    };
    let detail = heals.engine.heal(&heals.project, &id).await.unwrap();
    assert_eq!(detail.summary.state, HealState::Proposed);
    assert_eq!(detail.summary.proposal, Some(ProposalStatus::Pending));
    let proposal = detail.proposal.unwrap();
    assert_eq!(proposal.run_id, first);
    assert_eq!(proposal.verification_runs, 0);
    assert!(proposal.triage.is_none());
    assert_eq!(
        heals.script.made.load(std::sync::atomic::Ordering::SeqCst),
        0
    );
    let entries = collect(heals.engine.events(&id, 1).await).await;
    assert!(matches!(
        entries.last().map(|entry| &entry.event),
        Some(SessionEvent::HealStateChanged { .. })
    ));

    heals.engine.accept_heal(&heals.project, &id).await.unwrap();

    assert!(
        heals
            .flow_file("a.open")
            .contains("      selector: { id: \"new\" }\n      fallbacks: [{ id: \"old\" }]\n")
    );
    let second = run(&heals, &["a.open"]).await;
    assert_eq!(promoted(&heals, &second).await, []);
}

#[tokio::test]
async fn the_drifted_steps_of_a_called_flow_are_one_proposal_for_its_file() {
    let heals = Heals::new(
        &[
            (
                "a.sign-in",
                drifting("a.sign-in", &[("old1", "new1"), ("old2", "new2")]),
            ),
            ("b.account", calling("b.account", "a.sign-in")),
            ("c.cards", calling("c.cards", "a.sign-in")),
        ],
        &["new1", "new2"],
    )
    .await;
    let run = run(&heals, &["b.account", "c.cards"]).await;

    let ids = promoted(&heals, &run).await;

    let [id] = ids[..] else {
        panic!("one proposal: {ids:?}")
    };
    let proposal = heals
        .engine
        .heal(&heals.project, &id)
        .await
        .unwrap()
        .proposal;
    let proposal = proposal.unwrap();
    assert_eq!(proposal.flow_id, FlowId::new("b.account"));
    assert_eq!(proposal.also_failing, [FlowId::new("c.cards")]);
    let repairs: Vec<_> = proposal.repairs.iter().collect();
    let [repair] = repairs[..] else {
        panic!("one repair: {repairs:?}")
    };
    assert_eq!(repair.flow_id(), &FlowId::new("a.sign-in"));
    assert_eq!(repair.patch.patch.operations.len(), 2);
}

#[tokio::test]
async fn drift_counts_when_the_flow_failed_later() {
    let mut flow = drifting("a.open", &[("old", "new")]);
    flow.push_str(
        "  - id: s2\n    intent: Tap\n    tapOn:\n      selector: { id: \"gone\" }\n    \
         timeoutMs: 200\n",
    );
    let heals = Heals::new(&[("a.open", flow)], &["new"]).await;
    let run = run(&heals, &["a.open"]).await;

    assert_eq!(promoted(&heals, &run).await.len(), 1);
}

#[tokio::test]
async fn a_waiting_proposal_isnt_made_again() {
    let heals = renamed().await;
    let first = run(&heals, &["a.open"]).await;
    assert_eq!(promoted(&heals, &first).await.len(), 1);
    let second = run(&heals, &["a.open"]).await;

    assert_eq!(promoted(&heals, &first).await, []);
    assert_eq!(promoted(&heals, &second).await, []);
    assert_eq!(heals.engine.heals(&heals.project).await.unwrap().len(), 1);
}

#[tokio::test]
async fn a_rejected_change_is_offered_again_only_once_the_flow_has_changed() {
    let heals = renamed().await;
    let first = run(&heals, &["a.open"]).await;
    let id = promoted(&heals, &first).await[0];
    heals.engine.reject_heal(&heals.project, &id).await.unwrap();

    assert_eq!(promoted(&heals, &first).await, []);

    let file = heals.project.root.join(".crampet/flows/a.open.flow.yaml");
    let edited = heals
        .flow_file("a.open")
        .replace("Tap new", "Tap the button");
    fs::write(file, edited).unwrap();
    let second = run(&heals, &["a.open"]).await;

    assert_eq!(promoted(&heals, &second).await.len(), 1);
}

#[tokio::test]
async fn a_flow_changed_since_the_run_gets_no_proposal() {
    let heals = renamed().await;
    let run = run(&heals, &["a.open"]).await;
    let file = heals.project.root.join(".crampet/flows/a.open.flow.yaml");
    let edited = heals
        .flow_file("a.open")
        .replace("Tap new", "Tap the button");
    fs::write(file, edited).unwrap();

    assert_eq!(promoted(&heals, &run).await, []);
}

#[tokio::test]
async fn a_locked_step_gets_no_proposal() {
    let mut flow = drifting("a.open", &[("old", "new")]);
    flow.push_str("    locked: true\n");
    let heals = Heals::new(&[("a.open", flow)], &["new"]).await;
    let run = run(&heals, &["a.open"]).await;

    assert_eq!(promoted(&heals, &run).await, []);
}

#[tokio::test]
async fn there_is_no_proposal_with_healing_off() {
    let heals = renamed().await;
    let run = run(&heals, &["a.open"]).await;
    let file = heals.project.root.join(".crampet/crampet.yaml");
    let mut config = fs::read_to_string(&file).unwrap();
    config.push_str("healing: { mode: off }\n");
    fs::write(file, config).unwrap();

    assert_eq!(promoted(&heals, &run).await, []);
    assert_eq!(heals.engine.heals(&heals.project).await.unwrap(), []);
}
