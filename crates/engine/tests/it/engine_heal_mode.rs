//! Which heals start on their own and what `auto` may apply: the run's heal mode, from
//! `--heal` or `crampet.yaml`.

use std::fs;

use crate::heal::{Heal, Heals, tapping};
use crate::support::collect;
use crate::support::runs::on_sim_1;
use crampet_engine::session_event::{HealState, SessionEvent};
use crampet_engine::{HealRequest, ProposalStatus, RunRequest};
use crampet_execution::{HealMode, Trigger};
use crampet_primitives::{RunId, SessionId};

/// One flow, `a.open`, that taps `old`, in an app that has renamed it to `new`, with `healing`
/// in `crampet.yaml`.
async fn renamed(healing: &str) -> Heals {
    let heals = Heals::new(&[("a.open", tapping("a.open", &["old"]))], &["new"]).await;
    let file = heals.project.root.join(".crampet/crampet.yaml");
    let yaml = fs::read_to_string(&file).unwrap();
    fs::write(file, format!("{yaml}healing: {healing}\n")).unwrap();
    heals
}

/// Runs `a.open`, which fails, to the end; returns the run and the heal mode it recorded.
async fn run(heals: &Heals, request: RunRequest) -> (RunId, HealMode) {
    let request = RunRequest {
        flows: vec!["a.open".into()],
        ..request
    };
    let run = heals
        .engine
        .start_run(&heals.project, request)
        .await
        .unwrap();
    let mode = collect(heals.engine.events(&run.session, 1).await)
        .await
        .into_iter()
        .find_map(|entry| match entry.event {
            SessionEvent::RunStarted { setup, .. } => Some(setup.heal_mode),
            _ => None,
        });
    (run.run, mode.expect("a run that started"))
}

async fn automatic(heals: &Heals, run: &RunId) -> Vec<HealRequest> {
    let mut requests = heals
        .engine
        .automatic_heal_requests(&heals.project, run)
        .await
        .unwrap();
    for request in &mut requests {
        request.device = on_sim_1().device;
    }
    requests
}

/// Heals the failure of `run`, asked for on its own, into a pending proposal.
async fn proposed(heals: &Heals, run: &RunId) -> SessionId {
    let request = automatic(heals, run).await.remove(0);
    heals.script.drift();
    heals.script.heal(Heal::Tap("new"));
    let healed = heals.healed(request).await;
    assert_eq!(healed.state(), HealState::Proposed);
    healed.session
}

#[tokio::test]
async fn a_run_records_the_mode_of_heal_or_of_crampet_yaml_and_ci_takes_auto_only_from_heal() {
    // Given a project whose mode is auto
    let heals = renamed("{ mode: auto }").await;
    for (name, trigger, heal, mode) in [
        ("the project's mode", None, None, HealMode::Auto),
        ("CI", Some(Trigger::Ci), None, HealMode::Propose),
        (
            "CI with --heal auto",
            Some(Trigger::Ci),
            Some(HealMode::Auto),
            HealMode::Auto,
        ),
        ("--heal off", None, Some(HealMode::Off), HealMode::Off),
    ] {
        let mut request = RunRequest { heal, ..on_sim_1() };
        request.trigger = trigger.unwrap_or(request.trigger);

        // When a run starts
        let (_, recorded) = run(&heals, request).await;

        // Then it records the mode
        assert_eq!(recorded, mode, "{name}");
    }
}

#[tokio::test]
async fn a_run_with_heal_off_starts_nothing_and_asks_for_no_agent() {
    // Given a failed run with --heal off
    let heals = renamed("{ mode: propose }").await;
    let off = RunRequest {
        heal: Some(HealMode::Off),
        ..on_sim_1()
    };
    let (run, _) = run(&heals, off).await;

    // When its heals and promotions are asked for
    let requests = automatic(&heals, &run).await;
    let promoted = heals.engine.promote_fallbacks(&heals.project, &run).await;

    // Then there are none, and no agent was made
    assert_eq!(requests, []);
    assert_eq!(promoted.unwrap(), []);
    assert_eq!(
        heals.script.made.load(std::sync::atomic::Ordering::SeqCst),
        0
    );
}

#[tokio::test]
async fn auto_applies_a_proposal_within_the_limits() {
    // Given a pending proposal in auto mode
    let heals = renamed("{ mode: auto }").await;
    let (run, _) = run(&heals, on_sim_1()).await;
    let id = proposed(&heals, &run).await;

    // When it's auto-applied
    let applied = heals.engine.auto_apply_heal(&heals.project, &id).await;

    // Then the flow file is the patched flow
    assert!(applied.unwrap());
    let detail = heals.engine.heal(&heals.project, &id).await.unwrap();
    assert_eq!(detail.summary.proposal, Some(ProposalStatus::AutoApplied));
    let proposal = detail.proposal.unwrap();
    let repair = proposal.repairs.iter().next().unwrap();
    assert_eq!(heals.flow_file("a.open"), repair.patch.patched.yaml());
}

#[tokio::test]
async fn a_proposal_stays_pending_unless_the_mode_is_auto_and_it_is_within_the_limits() {
    // Given a mode or limits that don't allow applying
    for healing in [
        "{ mode: propose }",
        "{ mode: auto, autoApply: { minConfidence: 0.95 } }",
        "{ mode: auto, autoApply: { allowedOps: [waitFor] } }",
    ] {
        let heals = renamed(healing).await;
        let before = heals.flow_file("a.open");
        let (run, _) = run(&heals, on_sim_1()).await;
        let id = proposed(&heals, &run).await;

        // When it's auto-applied
        let applied = heals.engine.auto_apply_heal(&heals.project, &id).await;

        // Then nothing is written
        assert!(!applied.unwrap(), "{healing}");
        assert_eq!(heals.flow_file("a.open"), before, "{healing}");
        let status = heals.summary(&id).await.proposal;
        assert_eq!(status, Some(ProposalStatus::Pending), "{healing}");
    }
}

#[tokio::test]
async fn the_engine_that_ran_with_an_artifacts_folder_can_heal_the_run() {
    // Given a failed run that kept its artifacts elsewhere
    let heals = renamed("{ mode: propose }").await;
    let request = RunRequest {
        artifacts_directory: Some(heals.project.root.join("artifacts")),
        ..on_sim_1()
    };
    let (run, _) = run(&heals, request).await;

    // When it's healed
    let id = proposed(&heals, &run).await;

    // Then there's a pending proposal
    let status = heals.summary(&id).await.proposal;
    assert_eq!(status, Some(ProposalStatus::Pending));
}
