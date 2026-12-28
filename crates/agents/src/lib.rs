//! The Agents adapter: runs agents on the Claude Code CLI. The only crate that spawns `claude` or
//! talks to an LLM (boundary 3); it gets the tool endpoint's URL and token from Engine and never
//! depends on crampet-agent-tools.
//!
//! - `claude_code`: `ClaudeCodeCli` runs one `claude -p` per turn and reports `ClaudeCodeEvent`s
//!   (ADR-0007, ADR-0012).
//! - `AgentBackend`: what a role runs a turn on (`ClaudeCodeCli`; tests use a fake).
//! - `roles`: `AgentRole`, each role's default model, system prompt and output schema
//!   (`prompts/`), and the roles behind crampet-authoring's ports (`PlannerAgent`,
//!   `OperatorAgent`, `SynthesisReviewerAgent`) and crampet-healing's (`TriagerAgent`,
//!   `HealerAgent`).
//!
//! See docs/06-agents.md.

mod backend;
pub mod claude_code;
mod directories;
pub mod json;
mod key_store;
mod login_shell;
pub mod roles;

pub use backend::{AgentBackend, EventHandler, no_events};
pub use claude_code::{ClaudeCodeCli, ClaudeCodeEvent, ClaudeCodeResult, ClaudeModel, Turn};
pub use key_store::{
    AgentSecretStore, ApiKeyStore, KeyStoreName, KeychainAgentSecretStore, KeychainApiKeyStore,
};
pub use login_shell::{LoginShell, LoginShellReading};
pub use roles::{
    AgentRole, HealerAgent, HealerHost, OperatorAgent, PlannerAgent, SynthesisReviewerAgent,
    TriagerAgent,
};
