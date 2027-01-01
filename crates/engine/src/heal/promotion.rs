//! Proposals made from a run that passed through fallbacks (docs/07-healing.md, Selector drift as
//! an early warning): no agent, no device and no new run (D87). Each is a heal session that starts
//! and ends proposed, so it's listed, read and decided like any other.

use std::time::SystemTime;

use crampet_execution::{StepStatus, StepWarning};
use crampet_flows::StepId;
use crampet_healing::session::State;
use crampet_healing::{
    Cause, Decision, HealRecord, HealRepository, HealSession, Origin, Repair, promotion,
};
use crampet_persistence::{SessionStore, SqliteHealRepository};
use crampet_primitives::{CrampetError, FlowId, RunId, SecretRedaction, SessionId};
use crampet_projects::Project;
use crampet_projects::config::HealMode;

use super::failures::RunLog;
use super::no_target;
use crate::Engine;
use crate::heal_pipeline::record::logged;
use crate::live_session::LiveSession;
use crate::progress::RunProgress;
use crate::session_event::SessionEvent;

/// The steps of one flow file that passed through a fallback.
struct Drifted {
    flow: FlowId,
    /// Each with the fallback that passed, the first time it did.
    steps: Vec<(StepId, usize)>,
    /// The run's flows that ran them, in order: at least one.
    ran_by: Vec<FlowId>,
}

impl Engine {
    /// Proposes promoting the fallbacks that steps of the finished run `run` passed through: one
    /// proposal for each flow file, and the ids of those made, for `heal` and `accept_heal`.
    /// None with `healing.mode: off`, for a flow that has changed since the run, or for a change
    /// that's already waiting or was rejected. Fails as `heal_requests` does.
    pub async fn promote_fallbacks(
        &self,
        project: &Project,
        run: &RunId,
    ) -> Result<Vec<SessionId>, CrampetError> {
        let project = &Self::reload(project)?;
        if project.config.healing.mode == HealMode::Off {
            return Ok(Vec::new());
        }
        let Some(platform) = project.config.targets.platforms().first().copied() else {
            return Err(no_target());
        };
        let app_id = project.config.targets.target(platform)?.app_id().to_owned();
        let (run, folder) = self.finished_run(project, run).await?;
        let log = RunLog::read(&folder)?;
        let drifted = drifted(&log.progress);
        if drifted.is_empty() {
            return Ok(Vec::new());
        }
        let library = self.library(project).await?;
        // Held so that two calls don't both find a change not offered yet.
        let _lock = self.decision_lock()?;
        let repository = self.heal_repository()?;
        let offered = offered(&repository, project).await?;
        let mut proposed = Vec::new();
        for Drifted {
            flow,
            steps,
            mut ran_by,
        } in drifted
        {
            let Some(flow) = library
                .flow(&flow)
                .ok()
                .filter(|now| log.texts.get(&flow) == Some(&now.yaml()))
            else {
                continue;
            };
            let Some(repair) = promotion(flow, &steps) else {
                continue;
            };
            if offered
                .iter()
                .any(|(decision, earlier)| covers(*decision, earlier, &repair))
            {
                continue;
            }
            let Some(step) = flow
                .steps
                .iter()
                .find(|step| repair.patch.patched.step(step.id.as_str()) != Some(step))
            else {
                continue;
            };
            let cause = Cause {
                flow_id: flow.id.clone(),
                step: step.id.clone(),
                failed_flow: ran_by.remove(0),
                also_failing: ran_by,
            };
            let origin = Origin {
                id: SessionId::new(),
                project_id: project.id().clone(),
                run_id: run.id,
                app_id: app_id.clone(),
            };
            proposed.push(
                self.store_promotion(&repository, origin, cause, repair)
                    .await?,
            );
        }
        Ok(proposed)
    }

    async fn store_promotion(
        &self,
        repository: &SqliteHealRepository,
        origin: Origin,
        cause: Cause,
        repair: Repair,
    ) -> Result<SessionId, CrampetError> {
        let (session, events) = HealSession::promotion(origin, cause, repair);
        let Origin {
            id,
            project_id,
            run_id,
            ..
        } = session.origin().clone();
        let folder = SessionStore::new(&self.configuration().store).folder(&id, &project_id);
        // A flow file holds no secret's value, so there's nothing to redact.
        let log = LiveSession::new(id, folder, SecretRedaction::default())?;
        let mut record = HealRecord {
            id,
            project_id,
            run_id,
            flow_id: session.cause().failed_flow.clone(),
            started_at: SystemTime::now(),
            // A row says `proposed` only once its proposal is written.
            state: State::Reproducing,
            class: session.class(),
            cost_usd: 0.0,
            decision: None,
        };
        repository.insert(&record).await?;
        for event in events.iter().filter_map(|event| logged(&session, event)) {
            log.record(&event)?;
        }
        record.state = session.state();
        let proposal = session.proposal(record.cost_usd, record.started_at);
        repository.finish(&record, proposal.as_ref()).await?;
        log.record(&SessionEvent::HealStateChanged {
            state: record.state.into(),
            error: None,
        })?;
        tracing::info!(session = %id, run = %run_id, flow = %session.cause().flow_id, "fallback promotion proposed");
        Ok(id)
    }
}

/// Every repair already proposed for the project, with what was decided about it. One whose file
/// can't be read offers nothing.
async fn offered(
    repository: &SqliteHealRepository,
    project: &Project,
) -> Result<Vec<(Option<Decision>, Repair)>, CrampetError> {
    let mut offered = Vec::new();
    for heal in repository.heals(project.id()).await? {
        if let Ok(Some(proposal)) = repository.proposal(&heal.id).await {
            offered.extend(
                proposal
                    .repairs
                    .iter()
                    .map(|repair| (heal.decision, repair.clone())),
            );
        }
    }
    Ok(offered)
}

/// Whether `earlier` already offers `repair`: a waiting one that makes all its changes, or a
/// rejected one that is the same change. Both of the same flow text: a changed flow is asked again.
fn covers(decision: Option<Decision>, earlier: &Repair, repair: &Repair) -> bool {
    if earlier.patch.base != repair.patch.base {
        return false;
    }
    match decision {
        None => {
            let waiting = &earlier.patch.patch.operations;
            repair
                .patch
                .patch
                .operations
                .iter()
                .all(|operation| waiting.contains(operation))
        }
        Some(Decision::Rejected) => earlier.patch.patched == repair.patch.patched,
        // Accepted, then the flow was put back: it drifts again.
        Some(Decision::Accepted | Decision::AutoApplied) => false,
    }
}

/// The steps that passed through a fallback, by the flow file that owns them, in the order they
/// first ran. Every attempt of a flow counts, whatever the flow did later.
fn drifted(progress: &RunProgress) -> Vec<Drifted> {
    let mut drifted: Vec<Drifted> = Vec::new();
    let attempts = progress
        .flows
        .iter()
        .flat_map(|flow| flow.earlier.iter().chain([flow]));
    for attempt in attempts {
        for record in attempt.steps.iter().filter_map(|step| step.result.as_ref()) {
            // The last one: the fallback the step went on to act through.
            let fallback = record
                .warnings
                .iter()
                .rev()
                .find_map(|warning| match warning {
                    StepWarning::SelectorDrift { fallback } => Some(*fallback),
                    StepWarning::NoEffect | StepWarning::Interruption { .. } => None,
                });
            let (Some(fallback), Some(step), StepStatus::Passed) =
                (fallback, record.path.ids.last(), record.status)
            else {
                continue;
            };
            let known = drifted.iter().position(|d| d.flow == record.flow_id);
            let index = known.unwrap_or_else(|| {
                drifted.push(Drifted {
                    flow: record.flow_id.clone(),
                    steps: Vec::new(),
                    ran_by: Vec::new(),
                });
                drifted.len() - 1
            });
            let file = &mut drifted[index];
            if !file.steps.iter().any(|(known, _)| known == step) {
                file.steps.push((step.clone(), fallback));
            }
            if !file.ran_by.contains(&attempt.id) {
                file.ran_by.push(attempt.id.clone());
            }
        }
    }
    drifted
}
