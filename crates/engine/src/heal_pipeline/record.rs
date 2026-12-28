//! What a heal session records: its transitions in the event log's types, and its end in the
//! repository.

use std::time::SystemTime;

use crampet_healing::session::State;
use crampet_healing::{HealEvent, HealRecord, HealSession};
use crampet_primitives::CrampetError;

use super::{HealPipeline, Work};
use crate::session_event::{FlowText, SessionEvent};

impl HealPipeline {
    /// Logs the session's first events, those `HealSession::start` returned.
    pub(crate) fn started(
        &self,
        session: &HealSession,
        events: &[HealEvent],
    ) -> Result<(), CrampetError> {
        for event in events {
            if let Some(logged) = self.logged(session, event) {
                self.log.record(&logged)?;
            }
        }
        Ok(())
    }

    /// Logs what an input did. The terminal state is logged by `finish`, once the proposal is
    /// stored; why is kept for it.
    pub(super) fn log_events(
        &self,
        work: &mut Work,
        events: &[HealEvent],
    ) -> Result<(), CrampetError> {
        for event in events {
            if let HealEvent::EnvironmentFailed(error) | HealEvent::Failed(error) = event {
                work.error = Some(error.clone());
            }
            if let HealEvent::StateChanged(state) = event {
                tracing::info!(session = %self.log.id, state = %state, "heal state changed");
            }
            if let Some(logged) = self.logged(&work.session, event) {
                self.log.record(&logged)?;
            }
        }
        Ok(())
    }

    fn logged(&self, session: &HealSession, event: &HealEvent) -> Option<SessionEvent> {
        Some(match event {
            HealEvent::Started(cause) => SessionEvent::HealStarted {
                project_id: self.project.id().clone(),
                run_id: self.record.run_id,
                flow_id: cause.flow_id.clone(),
                step: cause.step.as_str().to_owned(),
                failed_flow_id: cause.failed_flow.clone(),
                also_failing: cause.also_failing.clone(),
            },
            HealEvent::Classified(class) => SessionEvent::HealClassified {
                class: (*class).into(),
            },
            HealEvent::Reproduced(reproduction) => SessionEvent::HealReproduced {
                outcome: (*reproduction).into(),
            },
            HealEvent::Triaged(triage) => SessionEvent::HealTriaged {
                class: triage.class().into(),
                confidence: triage.confidence(),
                rationale: triage.rationale().to_owned(),
            },
            HealEvent::Repaired {
                flow_id, reason, ..
            } => {
                let repair = session.repairs().get(flow_id)?;
                SessionEvent::HealRepaired {
                    base: FlowText::from(&repair.patch.base),
                    patched: FlowText::from(&repair.patch.patched),
                    reason: reason.clone(),
                }
            }
            HealEvent::VerificationPassed { runs } => SessionEvent::HealVerified { runs: *runs },
            HealEvent::VerificationFailed(error) => SessionEvent::HealVerificationFailed {
                error: error.clone(),
            },
            HealEvent::Unreachable { tried } => SessionEvent::HealUnreachable {
                tried: tried.clone(),
            },
            HealEvent::NeedsHuman { reason } => SessionEvent::HealNeedsHuman {
                reason: reason.clone(),
            },
            // The error rides on the state change that follows.
            HealEvent::EnvironmentFailed(_) | HealEvent::Failed(_) => return None,
            HealEvent::StateChanged(state) if state.is_terminal() => return None,
            HealEvent::StateChanged(state) => SessionEvent::HealStateChanged {
                state: (*state).into(),
                error: None,
            },
        })
    }

    /// Stores how the session ended, its proposal with it, then logs the end. A proposal that
    /// can't be stored isn't offered: the session ends `failed`.
    pub(super) async fn finish(&self, work: &Work, cost_usd: f64) -> Result<(), CrampetError> {
        let proposal = work.session.proposal(cost_usd, SystemTime::now());
        let mut record = HealRecord {
            state: work.session.state(),
            class: work.session.class(),
            cost_usd,
            ..self.record.clone()
        };
        let mut error = work.error.clone();
        if let Err(failure) = self.repository.finish(&record, proposal.as_ref()).await {
            record.state = State::Failed;
            // The first failure is the one to report.
            let _ = self.repository.finish(&record, None).await;
            error = Some(failure);
        }
        self.log.record(&SessionEvent::HealStateChanged {
            state: record.state.into(),
            error,
        })?;
        Ok(())
    }
}
