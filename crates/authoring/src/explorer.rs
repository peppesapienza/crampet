//! The Explorer port: the Operator.

use async_trait::async_trait;
use crampet_primitives::{CrampetError, SessionId};

use crate::plan::Plan;

/// The Operator: walks the approved plan on the device through Crampet's tools, which record the
/// session's `InteractionTrace` (docs/06-agents.md §1). crampet-agents implements it (#29).
///
/// A turn ends when the agent calls `finish` or `ask_user`; the next turn resumes the same agent
/// conversation (`claude --resume`), so the session names it.
#[async_trait]
pub trait Explorer: Send + Sync {
    async fn explore(
        &self,
        turn: ExplorationTurn,
        session: &SessionId,
    ) -> Result<ExplorationOutcome, CrampetError>;
}

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum ExplorationTurn {
    /// The first turn, once the plan's reused flows have run.
    Start(Plan),
    /// The human's answer to the agent's last question.
    Answer(String),
    /// Why the human rejected the recording; the agent goes on from the current screen.
    Feedback(String),
}

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum ExplorationOutcome {
    Finished(ExplorationReport),
    /// The agent called `ask_user`, or a dangerous action was refused and it was told to.
    Asked {
        question: String,
    },
}

/// What the agent's `finish` call says about the recording, for the human's review.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Default)]
pub struct ExplorationReport {
    pub summary: String,
    /// Checks the agent suggests ending the flow with, in words, for review. Synthesis reads them
    /// from the trace's `finish` entry, where each has its element (D68).
    pub proposed_assertions: Vec<String>,
}

impl ExplorationReport {
    pub fn new(summary: impl Into<String>, proposed_assertions: Vec<String>) -> Self {
        Self {
            summary: summary.into(),
            proposed_assertions,
        }
    }
}
