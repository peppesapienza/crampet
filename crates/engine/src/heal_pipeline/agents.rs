//! The states an agent answers: what the Triager and the Healer are given, with the secrets
//! hidden (boundary 7), what comes back, and the session's budget over both.

use std::future::Future;
use std::sync::Arc;

use crampet_device::Snapshot;
use crampet_execution::{Divergence, StepPath};
use crampet_flows::{Action, Flow, FlowLibrary, Step, StepId};
use crampet_healing::session::Input;
use crampet_healing::{HealOutcome, HealTask, HealTurn, Triage, TriageRequest};
use crampet_primitives::error::Code;
use crampet_primitives::{CrampetError, FlowId};

use super::ports::HealBench;
use super::{HealPipeline, Work, lost};
use crate::Engine;

impl HealPipeline {
    pub(super) async fn triage(&self, work: &mut Work) -> Result<Input, CrampetError> {
        let divergence = work
            .session
            .divergence()
            .cloned()
            .ok_or_else(|| lost("failure"))?;
        let request = self.triage_request(work, &divergence).await?;
        if let Err(error) = self.ready_agents(work).await {
            return Ok(self.agent_failed(&error));
        }
        let agents = work.agents.as_ref().ok_or_else(|| lost("agents"))?;
        Ok(
            match self
                .within_budget(work, agents.triager().triage(request))
                .await
            {
                Ok(triage) => Input::Triaged(Triage::new(
                    triage.class(),
                    triage.confidence(),
                    self.secrets.redaction.redacting(triage.rationale()),
                )?),
                Err(error) => self.agent_failed(&error),
            },
        )
    }

    pub(super) async fn heal(&self, work: &mut Work) -> Result<Input, CrampetError> {
        let turn = match work.session.retry() {
            Some(error) => HealTurn::Retry(error.clone()),
            None => HealTurn::Start(Box::new(self.task(work)?)),
        };
        let agents = work.agents.as_ref().ok_or_else(|| lost("agents"))?;
        let healed = self
            .within_budget(work, agents.healer().heal(turn, &self.log.id))
            .await;
        // An agent on a dead driver may give up on an intent the app still has.
        if let Some(input) = self.driver_failure(work).await {
            return Ok(input);
        }
        Ok(match healed {
            Ok(outcome) => self.redacted(outcome),
            Err(error) => self.agent_failed(&error),
        })
    }

    /// Made once, on the device the reproduction left.
    async fn ready_agents(&self, work: &mut Work) -> Result<(), CrampetError> {
        if work.agents.is_some() {
            return Ok(());
        }
        let device = work.device.as_ref().ok_or_else(|| lost("device"))?;
        let log = Arc::clone(work.log.as_ref().ok_or_else(|| lost("log"))?);
        let bench = HealBench {
            project: self.project.clone(),
            device: Arc::clone(&device.session),
            relauncher: Arc::clone(&device.relauncher) as _,
            secrets: Arc::clone(&self.secrets.provider),
            variables: self.variables.values.clone().into_iter().collect(),
            secret_names: self.secrets.values.keys().cloned().collect(),
            budget: log.budget(),
            backend: self.backend.clone().ok_or_else(|| lost("agent backend"))?,
            scratch: self.engine.agent_scratch(&self.log.id),
            log,
        };
        work.agents = Some(self.healing.agents(bench).await?);
        Ok(())
    }

    /// `call`, unless the session's budget is spent, and for no longer than it has left.
    async fn within_budget<T>(
        &self,
        work: &Work,
        call: impl Future<Output = Result<T, CrampetError>>,
    ) -> Result<T, CrampetError> {
        let spent = || {
            CrampetError::new(Code::BudgetExceeded, "The heal session's budget is spent")
                .with_hint("Raise agents.healer.budget in crampet.yaml")
        };
        let log = work.log.as_ref().ok_or_else(|| lost("log"))?;
        if log.budget().exceeded().is_some() {
            return Err(spent());
        }
        tokio::time::timeout_at(work.deadline, call)
            .await
            .unwrap_or_else(|_| Err(spent()))
    }

    fn agent_failed(&self, error: &CrampetError) -> Input {
        Input::AgentFailed(error.redacting(&self.secrets.redaction))
    }

    /// The outcome with its words redacted. A patch that writes a secret's value into a flow is
    /// refused: the proposal and the log would hold it.
    fn redacted(&self, outcome: HealOutcome) -> Input {
        let redaction = &self.secrets.redaction;
        match outcome {
            HealOutcome::Repaired { patch, reason } => {
                let text = patch.patched.yaml();
                if redaction.redacting(&text) != text {
                    return self.agent_failed(&CrampetError::new(
                        Code::AgentOutputInvalid,
                        "The repair would write a secret into the flow",
                    ));
                }
                Input::Healed(HealOutcome::Repaired {
                    patch,
                    reason: redaction.redacting(&reason),
                })
            }
            HealOutcome::Unreachable { tried } => Input::Healed(HealOutcome::Unreachable {
                tried: redaction.redacting(&tried),
            }),
        }
    }

    async fn triage_request(
        &self,
        work: &Work,
        divergence: &Divergence,
    ) -> Result<TriageRequest, CrampetError> {
        let library = self.repaired(work.session.repairs())?;
        let step = divergence
            .path
            .ids
            .last()
            .cloned()
            .ok_or_else(|| lost("failing step"))?;
        let redacted = |screen: &Snapshot| screen.redacting_secrets(&self.secrets.values);
        Ok(TriageRequest {
            flow: library.flow(&divergence.flow_id)?.clone(),
            step,
            intent: divergence.intent.clone(),
            error: divergence.error.redacting(&self.secrets.redaction),
            screen: divergence.snapshot.as_ref().map(redacted),
            last_green: self
                .last_green(&divergence.path)
                .await?
                .as_ref()
                .map(redacted),
        })
    }

    /// The screen of the step at `path` when the failed flow last passed.
    async fn last_green(&self, path: &StepPath) -> Result<Option<Snapshot>, CrampetError> {
        let evidence = self
            .engine
            .last_green_evidence(&self.flow.id, path, &self.run_session)
            .await?;
        evidence
            .map(|evidence| Engine::snapshot(&evidence.snapshot.file))
            .transpose()
    }

    fn task(&self, work: &Work) -> Result<HealTask, CrampetError> {
        let divergence = work.session.divergence().ok_or_else(|| lost("failure"))?;
        let triage = work.session.triage().ok_or_else(|| lost("triage"))?;
        let library = self.repaired(work.session.repairs())?;
        let step = divergence
            .path
            .ids
            .last()
            .cloned()
            .ok_or_else(|| lost("failing step"))?;
        Ok(HealTask {
            flow: library.flow(&divergence.flow_id)?.clone(),
            step,
            next_step: next_step(&library, &self.flow.id, &divergence.path.ids),
            error: divergence.error.redacting(&self.secrets.redaction),
            rationale: triage.rationale().to_owned(),
        })
    }
}

/// The step that runs after the one at `path` in the flow `top`: the next one of its flow, else
/// the next one after the `runFlow` step that called it, and so on out.
fn next_step(library: &FlowLibrary, top: &FlowId, path: &[StepId]) -> Option<Step> {
    let mut flow: Flow = library.flow(top).ok()?.clone();
    let mut next = None;
    for id in path {
        let index = flow.steps.iter().position(|step| step.id == *id)?;
        next = flow.steps.get(index + 1).cloned().or(next);
        if let Action::RunFlow(call) = &flow.steps[index].action {
            flow = library.flow(&call.reference).ok()?.clone();
        }
    }
    next
}
