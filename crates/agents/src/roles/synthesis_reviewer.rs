//! `SynthesisReviewerAgent.swift`.

use std::path::PathBuf;
use std::sync::Arc;

use async_trait::async_trait;
use crampet_authoring::{ReviewPatch, ReviewRequest, SynthesisReviewer};
use crampet_flows::FlowPatch;
use crampet_primitives::CrampetError;
use crampet_primitives::error::Code;
use serde::Deserialize;

use crate::backend::AgentBackend;
use crate::claude_code::ClaudeModel;
use crate::roles::{AgentRole, StructuredTurn, numbered, section};

/// The Synthesiser pass on an agent backend: one structured turn, no tools, answering with a
/// patch on the draft (docs/06-agents.md §1). `ReviewPatch` refuses a patch that drops or loosens
/// an assertion, whatever the prompt said (boundary 6).
#[derive(Debug, Clone)]
pub struct SynthesisReviewerAgent {
    backend: Arc<dyn AgentBackend>,
    pub model: ClaudeModel,
    /// Holds the role's working directory, always the same one so Claude Code's transcripts of
    /// its calls land in one folder.
    pub scratch_directory: PathBuf,
    /// Claude Code's spending cap for the call; a single-call role has no budget of its own
    /// (D38), so none by default.
    pub max_budget_usd: Option<f64>,
}

impl SynthesisReviewerAgent {
    pub fn new(backend: Arc<dyn AgentBackend>, scratch_directory: impl Into<PathBuf>) -> Self {
        Self {
            backend,
            model: AgentRole::Synthesizer.default_model(),
            scratch_directory: scratch_directory.into(),
            max_budget_usd: None,
        }
    }

    /// The role's input (docs/06-agents.md §1): the draft in its canonical YAML, the approved
    /// plan's steps and what the Operator said at the end, each in a tag, as data.
    pub fn prompt(request: &ReviewRequest) -> String {
        let summary: Vec<String> = std::iter::once(request.report.summary.clone())
            .chain(
                request
                    .report
                    .proposed_assertions
                    .iter()
                    .map(|check| format!("Proposed check: {check}")),
            )
            .collect();
        [
            section(&[request.draft.yaml()], "draft"),
            section(&numbered(&request.plan.intents), "plan"),
            section(&summary, "summary"),
        ]
        .join("\n")
    }
}

#[async_trait]
impl SynthesisReviewer for SynthesisReviewerAgent {
    /// `AGENT_BACKEND_UNAVAILABLE` when the turn fails, `BUDGET_EXCEEDED` when Claude Code's
    /// caps stop it, `AGENT_OUTPUT_INVALID` when the answer isn't a patch or isn't one a review
    /// may make.
    async fn review(&self, request: ReviewRequest) -> Result<ReviewPatch, CrampetError> {
        let answer = StructuredTurn {
            role: AgentRole::Synthesizer,
            name: "The Synthesiser pass",
            prompt: Self::prompt(&request),
            model: &self.model,
            max_budget_usd: self.max_budget_usd,
            scratch_directory: &self.scratch_directory,
            malformed,
        }
        .answer(self.backend.as_ref())
        .await?;
        let answer: Answer =
            serde_json::from_slice(&answer).map_err(|error| malformed(&error.to_string()))?;
        ReviewPatch::new(answer.operations, &request.draft)
            .map_err(|violation| malformed(&violation.to_string()))
    }
}

/// The structured answer, as `synthesizer.schema.json` describes it.
#[derive(Deserialize)]
struct Answer {
    operations: FlowPatch,
}

fn malformed(detail: &str) -> CrampetError {
    CrampetError::new(
        Code::AgentOutputInvalid,
        format!("The Synthesiser pass's answer isn't a patch a review may make: {detail}"),
    )
    .with_hint("Try again, or keep the draft as it is")
}
