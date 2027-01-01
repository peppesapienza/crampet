//! The `HealProposal` aggregate.

use std::collections::HashMap;
use std::time::SystemTime;

use crampet_primitives::wire::iso8601;
use crampet_primitives::{FlowId, ProjectId, RunId, SessionId};
use serde::{Deserialize, Deserializer, Serialize};

use crate::repair::Repairs;
use crate::triage::Triage;

/// What a heal session offers a person: repairs that made the failed flow pass (ADR-0005). It's
/// the content of the session's `proposal.json`, written once; the decision is kept beside it.
/// `HealSession::proposal` makes one.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct HealProposal {
    /// Its session's id: a session makes at most one.
    pub id: SessionId,
    #[serde(rename = "projectID")]
    pub project_id: ProjectId,
    #[serde(rename = "runID")]
    pub run_id: RunId,
    /// The flow that failed, which verified the repairs.
    #[serde(rename = "flowID")]
    pub flow_id: FlowId,
    pub also_failing: Vec<FlowId>,
    /// The least sure of the triages behind the repairs; `None` for a promoted fallback, which
    /// needs none.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub triage: Option<Triage>,
    /// At least one.
    #[serde(deserialize_with = "some_repairs")]
    pub repairs: Repairs,
    /// How many runs in a row passed with the repairs; 0 for a promoted fallback (D87).
    pub verification_runs: u32,
    /// What the session's agents cost, in US dollars.
    pub cost_usd: f64,
    #[serde(with = "iso8601")]
    pub created_at: SystemTime,
}

/// What was decided about a proposal.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Decision {
    Accepted,
    Rejected,
    /// The heal policy accepted it.
    AutoApplied,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum ProposalStatus {
    Pending,
    Accepted,
    Rejected,
    /// A flow file it repairs has changed since (D23). Worked out on read, never stored.
    Superseded,
    AutoApplied,
}

impl HealProposal {
    /// Its status, given the decision made, if any, and the current canonical text of the
    /// project's flows. A decision stands whatever the files say since.
    pub fn status(
        &self,
        decision: Option<Decision>,
        current: &HashMap<FlowId, String>,
    ) -> ProposalStatus {
        match decision {
            Some(decision) => decision.into(),
            None if self
                .repairs
                .iter()
                .all(|repair| current.get(repair.flow_id()) == Some(&repair.patch.base.yaml())) =>
            {
                ProposalStatus::Pending
            }
            None => ProposalStatus::Superseded,
        }
    }
}

impl From<Decision> for ProposalStatus {
    fn from(decision: Decision) -> Self {
        match decision {
            Decision::Accepted => ProposalStatus::Accepted,
            Decision::Rejected => ProposalStatus::Rejected,
            Decision::AutoApplied => ProposalStatus::AutoApplied,
        }
    }
}

fn some_repairs<'de, D: Deserializer<'de>>(deserializer: D) -> Result<Repairs, D::Error> {
    let repairs = Repairs::deserialize(deserializer)?;
    if repairs.is_empty() {
        return Err(serde::de::Error::custom("A proposal needs a repair"));
    }
    Ok(repairs)
}
