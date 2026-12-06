//! The Agents adapter: runs agents on the Claude Code CLI. The only crate that spawns `claude` or
//! talks to an LLM (boundary 3); it gets the tool endpoint's URL and token from Engine and never
//! depends on crampet-agent-tools.
//!
//! - `claude_code`: `ClaudeCodeCli` runs one `claude -p` per turn and reports `ClaudeCodeEvent`s
//!   (ADR-0007, ADR-0012).
//! - `AgentBackend`: what a role runs a turn on (`ClaudeCodeCli`; tests use a fake).
//!
//! Ported from `packages/core/Sources/Agents` (#299). See docs/06-agents.md.

mod backend;
pub mod claude_code;
mod directories;
pub mod json;
mod key_store;
mod login_shell;

pub use backend::{AgentBackend, EventHandler, no_events};
pub use claude_code::{ClaudeCodeCli, ClaudeCodeEvent, ClaudeCodeResult, ClaudeModel, Turn};
pub use key_store::{AgentSecretStore, ApiKeyStore};
pub use login_shell::{LoginShell, LoginShellReading};
