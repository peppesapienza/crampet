//! The Planner port.

use async_trait::async_trait;
use crampet_flows::FlowSummary;
use crampet_primitives::CrampetError;

use crate::plan::Plan;

/// Turns a journey's intent into a `Plan`: one structured call, no tools (docs/06-agents.md §1).
/// crampet-agents implements it (#28).
#[async_trait]
pub trait Planner: Send + Sync {
    async fn plan(&self, request: PlanRequest) -> Result<Plan, CrampetError>;
}

/// What the Planner reads.
#[derive(Debug, Clone, PartialEq)]
pub struct PlanRequest {
    pub intent: String,
    /// The project's flows, so it can reuse one (`auth.login`) instead of exploring it again.
    pub flows: Vec<FlowSummary>,
    /// The `${vars.…}` and `${secrets.…}` names the project's environments declare, never values.
    pub vars: Vec<String>,
    pub secrets: Vec<String>,
    pub revision: Option<Revision>,
}

/// The plan the human sent back, and why.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct Revision {
    pub plan: Plan,
    pub feedback: String,
}

impl PlanRequest {
    pub fn new(intent: impl Into<String>, flows: Vec<FlowSummary>) -> Self {
        Self {
            intent: intent.into(),
            flows,
            vars: Vec::new(),
            secrets: Vec::new(),
            revision: None,
        }
    }
}
