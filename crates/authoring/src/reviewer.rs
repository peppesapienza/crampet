//! The `SynthesisReviewer` port: the Synthesiser pass.

use async_trait::async_trait;
use crampet_flows::Flow;
use crampet_primitives::CrampetError;

use crate::explorer::ExplorationReport;
use crate::plan::Plan;
use crate::review_patch::ReviewPatch;

/// The Synthesiser pass: one structured call, no tools, that polishes the `Synthesizer`'s draft
/// as a patch (docs/06-agents.md §1). crampet-agents implements it (#30). It returns a
/// `ReviewPatch`, so a review that drops or loosens an assertion can't reach the flow (boundary
/// 6).
#[async_trait]
pub trait SynthesisReviewer: Send + Sync {
    async fn review(&self, request: ReviewRequest) -> Result<ReviewPatch, CrampetError>;
}

/// What the Synthesiser pass reads: the draft and a summary of how it was recorded.
#[derive(Debug, Clone, PartialEq)]
pub struct ReviewRequest {
    pub draft: Flow,
    /// The approved plan, whose intents the draft's steps are grouped under.
    pub plan: Plan,
    /// What the Operator's last `finish` said, with the checks it proposed in words.
    pub report: ExplorationReport,
}
