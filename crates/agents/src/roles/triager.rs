use std::path::PathBuf;
use std::sync::Arc;

use async_trait::async_trait;
use crampet_device::Snapshot;
use crampet_healing::{Triage, TriageRequest, Triager};
use crampet_primitives::CrampetError;
use crampet_primitives::error::Code;

use crate::backend::{AgentBackend, EventHandler, no_events};
use crate::claude_code::ClaudeModel;
use crate::roles::{AgentRole, StructuredTurn, section};

/// Triage on an agent backend: one structured turn, no tools, classing a failure the rules can't
/// (docs/06-agents.md §1). It reads text only: the screens as agent views (ADR-0021).
#[derive(Clone)]
pub struct TriagerAgent {
    backend: Arc<dyn AgentBackend>,
    pub model: ClaudeModel,
    /// Holds the role's working directory, as the other single-call roles' does.
    pub scratch_directory: PathBuf,
    /// Claude Code's spending cap for the call; none by default (D38).
    pub max_budget_usd: Option<f64>,
    /// Every event of the call, for the resolved model and the spend.
    pub on_event: EventHandler,
}

impl std::fmt::Debug for TriagerAgent {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("TriagerAgent")
            .field("backend", &self.backend)
            .field("model", &self.model)
            .field("scratch_directory", &self.scratch_directory)
            .field("max_budget_usd", &self.max_budget_usd)
            .finish_non_exhaustive()
    }
}

impl TriagerAgent {
    pub fn new(backend: Arc<dyn AgentBackend>, scratch_directory: impl Into<PathBuf>) -> Self {
        Self {
            backend,
            model: AgentRole::Triage.default_model(),
            scratch_directory: scratch_directory.into(),
            max_budget_usd: None,
            on_event: no_events(),
        }
    }

    /// The role's input, each part in a tag, as data, then what Crampet knows about the step.
    pub fn prompt(request: &TriageRequest) -> String {
        let step = request.flow.step(request.step.as_str());
        let kind = match step {
            Some(step) if step.action.is_assertion() => "is an assertion",
            Some(step) if step.is_locked => "is locked",
            _ => "is neither an assertion nor locked",
        };
        [
            section(&[request.flow.yaml()], "flow"),
            section(
                &[format!("{}: {}", request.step, request.intent)],
                "failing_step",
            ),
            section(&[request.error.line()], "error"),
            screen(
                request.screen.as_ref(),
                "screen",
                "No screen could be taken when it failed.",
            ),
            screen(
                request.last_green.as_ref(),
                "last_green_screen",
                "There is no earlier run that passed this step, so there is no last green screen.",
            ),
            format!("Step {} {kind}.", request.step),
        ]
        .join("\n")
    }
}

/// The screen as the agents see it, or `missing` in its place.
fn screen(snapshot: Option<&Snapshot>, tag: &str, missing: &str) -> String {
    match snapshot {
        // With what's off screen: a control pushed below the fold mustn't look removed.
        Some(snapshot) => section(&[snapshot.agent_view(true).to_string()], tag),
        None => missing.to_owned(),
    }
}

#[async_trait]
impl Triager for TriagerAgent {
    /// `AGENT_BACKEND_UNAVAILABLE` when the turn fails, `BUDGET_EXCEEDED` when Claude Code's
    /// caps stop it, `AGENT_OUTPUT_INVALID` when the answer isn't a triage.
    async fn triage(&self, request: TriageRequest) -> Result<Triage, CrampetError> {
        let answer = StructuredTurn {
            role: AgentRole::Triage,
            name: "Triage",
            prompt: Self::prompt(&request),
            model: &self.model,
            max_budget_usd: self.max_budget_usd,
            scratch_directory: &self.scratch_directory,
            malformed,
            on_event: Arc::clone(&self.on_event),
        }
        .answer(self.backend.as_ref())
        .await?;
        serde_json::from_slice(&answer).map_err(|error| malformed(&error.to_string()))
    }
}

#[track_caller]
fn malformed(detail: &str) -> CrampetError {
    CrampetError::new(
        Code::AgentOutputInvalid,
        format!("Triage's answer isn't a class, a confidence and a reason: {detail}"),
    )
}
