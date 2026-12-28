//! The agent roles of docs/06-agents.md §1 behind the Authoring and Healing ports.

mod conversation;
mod healer;
mod operator;
mod planner;
mod synthesis_reviewer;
mod triager;

use std::path::Path;
use std::time::Instant;

use crampet_primitives::error::Code;
use crampet_primitives::{CrampetError, SessionId};
use tracing::info;

pub use conversation::Spend;
pub use healer::{HealerAgent, HealerHost};
pub use operator::{OperatorAgent, OperatorHost};
pub use planner::PlannerAgent;
pub use synthesis_reviewer::SynthesisReviewerAgent;
pub use triager::TriagerAgent;

use crate::backend::{AgentBackend, EventHandler};
use crate::claude_code::{ClaudeCodeResult, ClaudeModel, Subtype, SystemPrompt, Turn};

/// A role, with its system prompt and output schema: files under `prompts/`, which are
/// contracts (13 §2).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum AgentRole {
    /// Turns the user's intent into a plan to review. One structured call, no tools.
    Planner,
    /// Drives the app through the device tools to complete a task.
    Operator,
    /// The Synthesiser pass: polishes the deterministic draft as a patch. One structured call,
    /// no tools.
    Synthesizer,
    /// Classes a failed step the rules can't. One structured call, no tools.
    Triage,
    /// Repairs a drifted step on the device, through the heal tools.
    Healer,
}

impl AgentRole {
    pub const ALL: [Self; 5] = [
        Self::Planner,
        Self::Operator,
        Self::Synthesizer,
        Self::Triage,
        Self::Healer,
    ];

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Planner => "planner",
            Self::Operator => "operator",
            Self::Synthesizer => "synthesizer",
            Self::Triage => "triage",
            Self::Healer => "healer",
        }
    }

    /// The model a role runs on unless the project's config says otherwise (docs/06-agents.md
    /// §4): the latest Sonnet, which in spike S5 completed the Operator task as reliably as
    /// Haiku, faster and for less. An alias, so it follows new Sonnet releases.
    pub fn default_model(self) -> ClaudeModel {
        ClaudeModel::SONNET
    }

    /// The role's system prompt, sent with `--system-prompt` (replacing Claude Code's default).
    pub fn system_prompt(self) -> &'static str {
        match self {
            Self::Planner => include_str!("../../prompts/planner.md"),
            Self::Operator => include_str!("../../prompts/operator.md"),
            Self::Synthesizer => include_str!("../../prompts/synthesizer.md"),
            Self::Triage => include_str!("../../prompts/triager.md"),
            Self::Healer => include_str!("../../prompts/healer.md"),
        }
    }

    /// The JSON Schema of the role's structured answer, for `--json-schema`; `None` for a role
    /// that ends through a tool.
    pub fn output_schema(self) -> Option<&'static str> {
        match self {
            Self::Planner => Some(include_str!("../../prompts/planner.schema.json")),
            Self::Synthesizer => Some(include_str!("../../prompts/synthesizer.schema.json")),
            Self::Triage => Some(include_str!("../../prompts/triager.schema.json")),
            Self::Operator | Self::Healer => None,
        }
    }
}

/// The arguments of a structured role's one turn.
struct StructuredTurn<'a> {
    role: AgentRole,
    /// Who answers, as error messages name it ("The Planner").
    name: &'a str,
    prompt: String,
    model: &'a ClaudeModel,
    max_budget_usd: Option<f64>,
    /// Holds the role's working directory, always the same one so Claude Code's transcripts of
    /// its calls land in one folder.
    scratch_directory: &'a Path,
    /// The role's `AGENT_OUTPUT_INVALID` error, for a turn that answered in prose.
    malformed: fn(&str) -> CrampetError,
    on_event: EventHandler,
}

impl StructuredTurn<'_> {
    /// Runs the turn, with no tools, and returns its JSON answer.
    async fn answer(self, backend: &dyn AgentBackend) -> Result<Vec<u8>, CrampetError> {
        let turn = Turn {
            model: Some(self.model.clone()),
            system_prompt: Some(SystemPrompt::Replacing(
                self.role.system_prompt().to_owned(),
            )),
            output_schema: self.role.output_schema().map(str::to_owned),
            max_budget_usd: self.max_budget_usd,
            ..Turn::new(self.prompt, self.scratch_directory.join(self.role.as_str()))
        };
        let started = log_started(self.role, self.model, None);
        let run = backend.run_with_events(turn, self.on_event).await;
        log_finished(self.role, None, started, &run);
        let result = run?;
        result.check_completed(self.name)?;
        result
            .structured_output
            .ok_or_else(|| (self.malformed)("It answered without the structured answer."))
    }
}

/// Logs a turn's start at `info` and returns when it began. The session is a looping role's.
pub(crate) fn log_started(
    role: AgentRole,
    model: &ClaudeModel,
    session: Option<&SessionId>,
) -> Instant {
    info!(role = role.as_str(), %model, session = session.map(tracing::field::display), "agent turn started");
    Instant::now()
}

/// Logs how a turn ended, with its cost and the turns Claude Code ran. Never the answer.
pub(crate) fn log_finished(
    role: AgentRole,
    session: Option<&SessionId>,
    started: Instant,
    run: &Result<ClaudeCodeResult, CrampetError>,
) {
    let elapsed_ms = u64::try_from(started.elapsed().as_millis()).unwrap_or(u64::MAX);
    let session = session.map(tracing::field::display);
    match run {
        Err(error) => info!(
            role = role.as_str(), session, outcome = "failed", code = %error.code, elapsed_ms,
            "agent turn finished"
        ),
        Ok(result) => {
            let outcome = match result.failure_code() {
                None => "ok",
                Some(Code::BudgetExceeded) => "refused",
                Some(_) => "failed",
            };
            info!(
                role = role.as_str(),
                session,
                outcome,
                code = result.failure_code().map(tracing::field::display),
                elapsed_ms,
                turns = result.turns,
                cost_usd = result.cost_usd,
                input_tokens = result.usage.input_tokens,
                output_tokens = result.usage.output_tokens,
                "agent turn finished"
            );
        }
    }
}

impl ClaudeCodeResult {
    /// The code `check_completed` fails with, `None` for a turn that completed.
    pub(crate) fn failure_code(&self) -> Option<Code> {
        if self.subtype.as_ref().is_some_and(|subtype| {
            *subtype == Subtype::ERROR_MAX_BUDGET_USD || *subtype == Subtype::ERROR_MAX_TURNS
        }) {
            Some(Code::BudgetExceeded)
        } else if self.is_error {
            Some(Code::AgentBackendUnavailable)
        } else {
            None
        }
    }

    /// `BUDGET_EXCEEDED` when Claude Code's caps stopped the turn, `AGENT_BACKEND_UNAVAILABLE`
    /// when it failed (a bad key, an API error). `name` is who ran it ("The Planner").
    pub(crate) fn check_completed(&self, name: &str) -> Result<(), CrampetError> {
        if let Some(subtype) = self.subtype.as_ref().filter(|subtype| {
            **subtype == Subtype::ERROR_MAX_BUDGET_USD || **subtype == Subtype::ERROR_MAX_TURNS
        }) {
            return Err(CrampetError::new(
                Code::BudgetExceeded,
                format!("{name} stopped before it answered ({subtype})"),
            ));
        }
        if self.is_error {
            return Err(CrampetError::new(
                Code::AgentBackendUnavailable,
                format!(
                    "{name}'s turn failed: {}",
                    self.text.as_deref().unwrap_or("no reason given")
                ),
            )
            .with_hint("Check the agent sign-in in Settings, or run `crampet doctor`"));
        }
        Ok(())
    }
}

/// The lines in a `<tag>`, `(none)` when empty: how a role's prompt marks text as data. Every
/// closing tag inside is broken up, so the data can't end a section (screen text reaches the
/// prompts through the Operator's summary).
pub(crate) fn section<S: AsRef<str>>(lines: &[S], tag: &str) -> String {
    let body = if lines.is_empty() {
        "(none)".to_owned()
    } else {
        lines
            .iter()
            .map(AsRef::as_ref)
            .collect::<Vec<_>>()
            .join("\n")
    };
    format!("<{tag}>\n{}\n</{tag}>", body.replace("</", "<\\/"))
}

/// `1. first`, `2. second`, …
pub(crate) fn numbered(items: &[String]) -> Vec<String> {
    items
        .iter()
        .enumerate()
        .map(|(index, item)| format!("{}. {item}", index + 1))
        .collect()
}
