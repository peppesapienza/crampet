//! The `Healer` port.

use async_trait::async_trait;
use crampet_flows::{Flow, Step, StepId};
use crampet_primitives::{CrampetError, SessionId};

use crate::heal_patch::HealPatch;

/// Reaches the failing step's intent on the live device, through Crampet's tools, and says how
/// the flow must change (docs/06-agents.md §1). crampet-agents implements it (#48).
///
/// A spent budget is a `BUDGET_EXCEEDED` error.
#[async_trait]
pub trait Healer: Send + Sync {
    async fn heal(&self, turn: HealTurn, session: &SessionId) -> Result<HealOutcome, CrampetError>;
}

#[derive(Debug, Clone, PartialEq)]
pub enum HealTurn {
    /// A new conversation about one failing step.
    Start(Box<HealTask>),
    /// The last patch failed its verification at the same step, and why: the conversation of
    /// the last `Start` goes on.
    Retry(CrampetError),
}

#[derive(Debug, Clone, PartialEq)]
pub struct HealTask {
    /// The flow that owns the failing step, with the session's earlier repairs: what to patch.
    pub flow: Flow,
    pub step: StepId,
    /// The step that runs next, in this flow or its caller: where the Healer must leave the app.
    pub next_step: Option<Step>,
    pub error: CrampetError,
    /// Why triage called it drift.
    pub rationale: String,
}

#[derive(Debug, Clone, PartialEq)]
pub enum HealOutcome {
    Repaired {
        patch: Box<HealPatch>,
        reason: String,
    },
    /// The intent can't be reached, and what the Healer tried: a suspected regression.
    Unreachable { tried: String },
}
