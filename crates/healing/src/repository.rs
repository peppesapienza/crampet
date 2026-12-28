//! The `HealRepository` port.

use std::time::SystemTime;

use async_trait::async_trait;
use crampet_primitives::{CrampetError, FlowId, ProjectId, RunId, SessionId};

use crate::proposal::{Decision, HealProposal};
use crate::session::State;
use crate::triage::FailureClass;

/// What the index keeps of one heal session.
#[derive(Debug, Clone, PartialEq)]
pub struct HealRecord {
    pub id: SessionId,
    pub project_id: ProjectId,
    pub run_id: RunId,
    /// The flow that failed.
    pub flow_id: FlowId,
    pub started_at: SystemTime,
    /// Where the session is, or ended; `Proposed` means it has a proposal.
    pub state: State,
    pub class: Option<FailureClass>,
    pub cost_usd: f64,
    /// About its proposal.
    pub decision: Option<Decision>,
}

/// Heals and their proposals: the session folders' files, and the `heals` table of the index,
/// which can be rebuilt from them (D37, ADR-0021). Persistence implements it (#50). Only Engine
/// writes.
#[async_trait]
pub trait HealRepository: Send + Sync {
    /// Records a heal as its session starts.
    async fn insert(&self, heal: &HealRecord) -> Result<(), CrampetError>;

    /// Records how a heal ended (`state`, `class`, `cost_usd`) and, when `Proposed`, its
    /// proposal, which is written once.
    async fn finish(
        &self,
        heal: &HealRecord,
        proposal: Option<&HealProposal>,
    ) -> Result<(), CrampetError>;

    /// A project's heals, newest first.
    async fn heals(&self, project: &ProjectId) -> Result<Vec<HealRecord>, CrampetError>;

    async fn heal(&self, id: &SessionId) -> Result<Option<HealRecord>, CrampetError>;

    /// The proposal of a heal that made one; an error when its file can't be read.
    async fn proposal(&self, id: &SessionId) -> Result<Option<HealProposal>, CrampetError>;

    /// Records the decision about a heal's proposal, once: `INVALID_ARGS` when it has no
    /// proposal or is already decided, so of two processes one wins.
    async fn decide(&self, id: &SessionId, decision: Decision) -> Result<(), CrampetError>;
}
