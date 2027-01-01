//! Promoting the fallbacks a run passed through: a proposal with no agent, listed and decided like
//! any heal's. Recorded in the store, as on a live platform.

use crate::support;

use crate::heal;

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

/// Renames `a.open`'s step, so its file is no longer what a run used.
fn edit(heals: &Heals) {
    let file = heals.project.root.join(".crampet/flows/a.open.flow.yaml");
    let edited = heals
        .flow_file("a.open")
        .replace("Tap new", "Tap the button");
    fs::write(file, edited).unwrap();
}

fn turn_healing_off(heals: &Heals) {
    let file = heals.project.root.join(".crampet/crampet.yaml");
    let mut config = fs::read_to_string(&file).unwrap();
    config.push_str("healing: { mode: off }\n");
    fs::write(file, config).unwrap();
}

#[tokio::test]
async fn a_passed_fallback_is_a_proposal_that_needs_no_agent_and_can_be_accepted() {
    // Given a run that passed through a fallback
    let heals = renamed().await;
    let first = run(&heals, &["a.open"]).await;

    // When its fallbacks are promoted
    let ids = promoted(&heals, &first).await;

    // Then there's a pending proposal no agent made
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

    // When it's accepted
    heals.engine.accept_heal(&heals.project, &id).await.unwrap();

    // Then the two selectors swap and the next run has nothing to promote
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
    // Given two flows that call one whose two steps drifted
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

    // When they're promoted
    let ids = promoted(&heals, &run).await;

    // Then one proposal patches the called file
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
    // Given a flow that drifts at one step and fails at the next
    let mut flow = drifting("a.open", &[("old", "new")]);
    flow.push_str(
        "  - id: s2\n    intent: Tap\n    tapOn:\n      selector: { id: \"gone\" }\n    \
         timeoutMs: 200\n",
    );
    let heals = Heals::new(&[("a.open", flow)], &["new"]).await;
    let run = run(&heals, &["a.open"]).await;

    // When / Then the drift is still promoted
    assert_eq!(promoted(&heals, &run).await.len(), 1);
}

#[tokio::test]
async fn a_waiting_proposal_isnt_made_again() {
    // Given a proposal waiting, and another run with the same drift
    let heals = renamed().await;
    let first = run(&heals, &["a.open"]).await;
    assert_eq!(promoted(&heals, &first).await.len(), 1);
    let second = run(&heals, &["a.open"]).await;

    // When / Then neither run makes another
    assert_eq!(promoted(&heals, &first).await, []);
    assert_eq!(promoted(&heals, &second).await, []);
    assert_eq!(heals.engine.heals(&heals.project).await.unwrap().len(), 1);
}

#[tokio::test]
async fn a_rejected_change_is_offered_again_only_once_the_flow_has_changed() {
    // Given a rejected proposal
    let heals = renamed().await;
    let first = run(&heals, &["a.open"]).await;
    let id = promoted(&heals, &first).await[0];
    heals.engine.reject_heal(&heals.project, &id).await.unwrap();

    // When / Then the same run offers nothing
    assert_eq!(promoted(&heals, &first).await, []);

    // When / Then after an edit, a new run offers it again
    edit(&heals);
    let second = run(&heals, &["a.open"]).await;

    assert_eq!(promoted(&heals, &second).await.len(), 1);
}

#[tokio::test]
async fn nothing_is_proposed_for_a_changed_flow_a_locked_step_or_healing_off() {
    let nothing: fn(&Heals) = |_| {};
    for (name, extra, before_the_run, after_the_run) in [
        ("changed since the run", "", nothing, edit as fn(&Heals)),
        ("locked step", "    locked: true\n", nothing, nothing),
        ("healing off", "", turn_healing_off as fn(&Heals), nothing),
    ] {
        // Given a run that passed through a fallback
        let mut flow = drifting("a.open", &[("old", "new")]);
        flow.push_str(extra);
        let heals = Heals::new(&[("a.open", flow)], &["new"]).await;
        before_the_run(&heals);
        let run = run(&heals, &["a.open"]).await;
        after_the_run(&heals);

        // When it's promoted
        let ids = promoted(&heals, &run).await;

        // Then there is no proposal
        assert_eq!(ids, [], "{name}");
        let recorded = heals.engine.heals(&heals.project).await.unwrap();
        assert_eq!(recorded, [], "{name}");
    }
}
