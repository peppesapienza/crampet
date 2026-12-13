use std::path::PathBuf;
use std::sync::Arc;

use async_trait::async_trait;
use crampet_authoring::plan::Question;
use crampet_authoring::{Plan, PlanRequest, Planner};
use crampet_primitives::error::Code;
use crampet_primitives::{CrampetError, FlowId};
use serde::Deserialize;

use crate::backend::{AgentBackend, EventHandler, no_events};
use crate::claude_code::ClaudeModel;
use crate::roles::{AgentRole, StructuredTurn, numbered, section};

/// The Planner role on an agent backend: one structured turn, no tools (docs/06-agents.md §1).
#[derive(Clone)]
pub struct PlannerAgent {
    backend: Arc<dyn AgentBackend>,
    pub model: ClaudeModel,
    /// Holds the Planner's working directory, always the same one so Claude Code's transcripts
    /// of its calls land in one folder instead of one per call.
    pub scratch_directory: PathBuf,
    /// Claude Code's spending cap for the call; a single-call role has no budget of its own
    /// (D38), so none by default.
    pub max_budget_usd: Option<f64>,
    /// Every event of the call: `system/init` names the resolved model (D12), the result what it
    /// spent, which the port doesn't return.
    pub on_event: EventHandler,
}

impl std::fmt::Debug for PlannerAgent {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("PlannerAgent")
            .field("backend", &self.backend)
            .field("model", &self.model)
            .field("scratch_directory", &self.scratch_directory)
            .field("max_budget_usd", &self.max_budget_usd)
            .finish_non_exhaustive()
    }
}

impl PlannerAgent {
    pub fn new(backend: Arc<dyn AgentBackend>, scratch_directory: impl Into<PathBuf>) -> Self {
        Self {
            backend,
            model: AgentRole::Planner.default_model(),
            scratch_directory: scratch_directory.into(),
            max_budget_usd: None,
            on_event: no_events(),
        }
    }

    /// The role's input (docs/06-agents.md §1): the intent, the project's flows and names, and,
    /// in a revision, the plan sent back with the person's feedback. Everything the person or
    /// the project wrote sits in a tag, as data.
    pub fn prompt(request: &PlanRequest) -> String {
        let flows: Vec<String> = request
            .flows
            .iter()
            .map(|flow| format!("{}: {} — {}", flow.id, flow.name, flow.intent))
            .collect();
        let mut sections = vec![
            section(&[&request.intent], "intent"),
            section(&flows, "flows"),
            section(&request.vars, "vars"),
            section(&request.secrets, "secrets"),
        ];
        if let Some(revision) = &request.revision {
            sections.extend([
                section(&[prompt_text(&revision.plan)], "previous_plan"),
                section(&[&revision.feedback], "feedback"),
                "Revise the previous plan as the feedback asks.".to_owned(),
            ]);
        }
        sections.join("\n")
    }
}

#[async_trait]
impl Planner for PlannerAgent {
    /// `AGENT_BACKEND_UNAVAILABLE` when the turn fails (a bad key, no `claude`),
    /// `BUDGET_EXCEEDED` when Claude Code's caps stop it, `AGENT_OUTPUT_INVALID` when the answer
    /// isn't a plan the project can use.
    async fn plan(&self, request: PlanRequest) -> Result<Plan, CrampetError> {
        let answer = StructuredTurn {
            role: AgentRole::Planner,
            name: "The Planner",
            prompt: Self::prompt(&request),
            model: &self.model,
            max_budget_usd: self.max_budget_usd,
            scratch_directory: &self.scratch_directory,
            malformed,
            on_event: Arc::clone(&self.on_event),
        }
        .answer(self.backend.as_ref())
        .await?;
        let answer: Answer =
            serde_json::from_slice(&answer).map_err(|error| malformed(&error.to_string()))?;
        answer.plan(&request)
    }
}

/// The structured answer, as `planner.schema.json` describes it.
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Answer {
    intents: Vec<String>,
    reused_flows: Vec<FlowId>,
    vars: Vec<String>,
    secrets: Vec<String>,
    open_questions: Vec<String>,
}

impl Answer {
    /// The `Plan`, refused when it breaks `Plan`'s invariants or uses what the request lacks.
    /// The questions the person already answered in the plan being revised stay answered.
    fn plan(self, request: &PlanRequest) -> Result<Plan, CrampetError> {
        let answered: Vec<Question> = request.revision.as_ref().map_or_default(|revision| {
            revision
                .plan
                .open_questions
                .iter()
                .filter(|question| question.answer.is_some())
                .cloned()
                .collect()
        });
        let asked: Vec<Question> = self
            .open_questions
            .iter()
            .map(|text| trimmed(text))
            .filter(|text| !answered.iter().any(|question| question.text == *text))
            .map(Question::new)
            .collect();
        let plan = Plan::with(
            self.intents.iter().map(|intent| trimmed(intent)).collect(),
            self.reused_flows,
            self.vars,
            self.secrets,
            answered.into_iter().chain(asked).collect(),
        )
        .and_then(|plan| plan.check(request).map(|()| plan));
        plan.map_err(|error| malformed(&error.message))
    }
}

/// The plan as the Planner reads it back when it revises it.
fn prompt_text(plan: &Plan) -> String {
    let reused = if plan.reused_flows.is_empty() {
        "(none)".to_owned()
    } else {
        plan.reused_flows
            .iter()
            .map(FlowId::as_str)
            .collect::<Vec<_>>()
            .join(", ")
    };
    let mut lines = vec![format!("Reused flows: {reused}"), "Steps:".to_owned()];
    lines.extend(numbered(&plan.intents));
    if !plan.vars.is_empty() {
        lines.push(format!("Variables: {}", plan.vars.join(", ")));
    }
    if !plan.secrets.is_empty() {
        lines.push(format!("Secrets: {}", plan.secrets.join(", ")));
    }
    for question in &plan.open_questions {
        let answer = question.answer.as_ref().map_or_else(
            || "unanswered".to_owned(),
            |answer| format!("answered: {answer}"),
        );
        lines.push(format!("Question: {} — {answer}", question.text));
    }
    lines.join("\n")
}

#[track_caller]
fn malformed(detail: &str) -> CrampetError {
    CrampetError::new(
        Code::AgentOutputInvalid,
        format!("The Planner's answer isn't a usable plan: {detail}"),
    )
    .with_hint("Try again, or reword the intent")
}

/// Swift's `trimmingCharacters(in: .whitespacesAndNewlines)`.
fn trimmed(text: &str) -> String {
    text.trim().to_owned()
}
