//! Which heals start on their own and what `auto` may apply: the run's heal mode, from
//! `--heal` or `crampet.yaml`.

mod support;

#[path = "support/heal.rs"]
mod heal;

use std::fs;

use crampet_engine::session_event::{HealState, SessionEvent};
use crampet_engine::{HealRequest, ProposalStatus, RunRequest};
use crampet_execution::{HealMode, Trigger};
use crampet_primitives::{RunId, SessionId};
use heal::{Heal, Heals, tapping};
use support::collect;
use support::runs::on_sim_1;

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
    let heals = renamed("{ mode: auto }").await;
    let ci = RunRequest {
        trigger: Trigger::Ci,
        ..on_sim_1()
    };
    for (request, mode) in [
        (on_sim_1(), HealMode::Auto),
        (ci.clone(), HealMode::Propose),
        (
            RunRequest {
                heal: Some(HealMode::Auto),
                ..ci
            },
            HealMode::Auto,
        ),
        (
            RunRequest {
                heal: Some(HealMode::Off),
                ..on_sim_1()
            },
            HealMode::Off,
        ),
    ] {
        assert_eq!(run(&heals, request).await.1, mode);
    }
}

#[tokio::test]
async fn a_run_with_heal_off_starts_nothing_and_asks_for_no_agent() {
    let heals = renamed("{ mode: propose }").await;
    let off = RunRequest {
        heal: Some(HealMode::Off),
        ..on_sim_1()
    };
    let (run, _) = run(&heals, off).await;

    assert_eq!(automatic(&heals, &run).await, []);
    let promoted = heals.engine.promote_fallbacks(&heals.project, &run).await;
    assert_eq!(promoted.unwrap(), []);
    assert_eq!(
        heals.script.made.load(std::sync::atomic::Ordering::SeqCst),
        0
    );
}

#[tokio::test]
async fn auto_applies_a_proposal_within_the_limits() {
    let heals = renamed("{ mode: auto }").await;
    let (run, _) = run(&heals, on_sim_1()).await;
    let id = proposed(&heals, &run).await;

    let applied = heals.engine.auto_apply_heal(&heals.project, &id).await;

    assert!(applied.unwrap());
    let detail = heals.engine.heal(&heals.project, &id).await.unwrap();
    assert_eq!(detail.summary.proposal, Some(ProposalStatus::AutoApplied));
    let patched = detail
        .proposal
        .unwrap()
        .repairs
        .iter()
        .next()
        .cloned()
        .unwrap();
    assert_eq!(heals.flow_file("a.open"), patched.patch.patched.yaml());
}

#[tokio::test]
async fn auto_leaves_a_proposal_over_the_limits_pending() {
    for healing in [
        "{ mode: auto, autoApply: { minConfidence: 0.95 } }",
        "{ mode: auto, autoApply: { allowedOps: [waitFor] } }",
    ] {
        let heals = renamed(healing).await;
        let before = heals.flow_file("a.open");
        let (run, _) = run(&heals, on_sim_1()).await;
        let id = proposed(&heals, &run).await;

        let applied = heals.engine.auto_apply_heal(&heals.project, &id).await;

        assert!(!applied.unwrap(), "{healing}");
        assert_eq!(heals.flow_file("a.open"), before);
        assert_eq!(
            heals.summary(&id).await.proposal,
            Some(ProposalStatus::Pending)
        );
    }
}

#[tokio::test]
async fn a_run_that_proposes_applies_nothing() {
    let heals = renamed("{ mode: propose }").await;
    let before = heals.flow_file("a.open");
    let (run, _) = run(&heals, on_sim_1()).await;
    let id = proposed(&heals, &run).await;

    let applied = heals.engine.auto_apply_heal(&heals.project, &id).await;

    assert!(!applied.unwrap());
    assert_eq!(heals.flow_file("a.open"), before);
}

#[tokio::test]
async fn the_engine_that_ran_with_an_artifacts_folder_can_heal_the_run() {
    let heals = renamed("{ mode: propose }").await;
    let request = RunRequest {
        artifacts_directory: Some(heals.project.root.join("artifacts")),
        ..on_sim_1()
    };
    let (run, _) = run(&heals, request).await;

    let id = proposed(&heals, &run).await;

    assert_eq!(
        heals.summary(&id).await.proposal,
        Some(ProposalStatus::Pending)
    );
}
