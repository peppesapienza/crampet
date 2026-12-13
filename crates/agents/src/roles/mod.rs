//! The agent roles of docs/06-agents.md §1 behind crampet-authoring's ports.

mod operator;
mod planner;
mod synthesis_reviewer;

use std::path::Path;

use crampet_primitives::CrampetError;
use crampet_primitives::error::Code;

pub use operator::{OperatorAgent, OperatorHost, Spend};
pub use planner::PlannerAgent;
pub use synthesis_reviewer::SynthesisReviewerAgent;

use crate::backend::{AgentBackend, EventHandler};
use crate::claude_code::{ClaudeCodeResult, ClaudeModel, Subtype, SystemPrompt, Turn};

/// A role, with its system prompt and output schema: the Swift build's `Prompts/` files, byte
/// for byte (a contract, 13 §2).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum AgentRole {
    /// Turns the user's intent into a plan to review. One structured call, no tools.
    Planner,
    /// Drives the app through the device tools to complete a task.
    Operator,
    /// The Synthesiser pass: polishes the deterministic draft as a patch. One structured call,
    /// no tools.
    Synthesizer,
}

impl AgentRole {
    pub const ALL: [Self; 3] = [Self::Planner, Self::Operator, Self::Synthesizer];

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Planner => "planner",
            Self::Operator => "operator",
            Self::Synthesizer => "synthesizer",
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
        }
    }

    /// The JSON Schema of the role's structured answer, for `--json-schema`; `None` for a role
    /// that ends through a tool.
    pub fn output_schema(self) -> Option<&'static str> {
        match self {
            Self::Planner => Some(include_str!("../../prompts/planner.schema.json")),
            Self::Synthesizer => Some(include_str!("../../prompts/synthesizer.schema.json")),
            Self::Operator => None,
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
        let result = backend.run_with_events(turn, self.on_event).await?;
        result.check_completed(self.name)?;
        result
            .structured_output
            .ok_or_else(|| (self.malformed)("It answered without the structured answer."))
    }
}

impl ClaudeCodeResult {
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
