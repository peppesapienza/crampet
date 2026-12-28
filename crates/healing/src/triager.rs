//! The `Triager` port.

use async_trait::async_trait;
use crampet_device::Snapshot;
use crampet_flows::{Flow, StepId};
use crampet_primitives::CrampetError;

use crate::triage::Triage;

/// Classes a failure the rules can't: one structured call, no tools (docs/06-agents.md §1).
/// crampet-agents implements it (#47).
#[async_trait]
pub trait Triager: Send + Sync {
    async fn triage(&self, request: TriageRequest) -> Result<Triage, CrampetError>;
}

/// What the Triager reads: text only, never a screenshot, which can't be redacted (ADR-0021).
/// Engine redacts the secrets in it first (boundary 7).
#[derive(Debug, Clone, PartialEq)]
pub struct TriageRequest {
    /// The flow that owns the failing step.
    pub flow: Flow,
    pub step: StepId,
    /// What the step is for.
    pub intent: String,
    pub error: CrampetError,
    /// The screen it stopped on, when one could be taken.
    pub screen: Option<Snapshot>,
    /// The screen of the same step in the last run that passed; `None` when none did.
    pub last_green: Option<Snapshot>,
}
