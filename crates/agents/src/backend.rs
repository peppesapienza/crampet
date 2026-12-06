//! `AgentBackend.swift`: what a role runs a turn on.

use std::future::Future;
use std::pin::Pin;
use std::sync::Arc;

use async_trait::async_trait;
use crampet_primitives::CrampetError;

use crate::claude_code::{ClaudeCodeCli, ClaudeCodeEvent, ClaudeCodeResult, Turn};

/// Called with each event of a turn as it arrives. It may outlive the turn's future: a dropped
/// turn's child is stopped, and the events it prints on its way out (the result, with its cost)
/// still reach the handler.
pub type EventHandler =
    Arc<dyn Fn(ClaudeCodeEvent) -> Pin<Box<dyn Future<Output = ()> + Send>> + Send + Sync>;

/// A handler that ignores every event.
pub fn no_events() -> EventHandler {
    Arc::new(|_| Box::pin(async {}))
}

/// Runs one agent turn. `ClaudeCodeCli` is the only backend (ADR-0007), so a turn is still
/// Claude Code's; it gets generalised, with an ADR, when a second backend arrives. Roles take this
/// instead of the CLI so tests can replace it.
#[async_trait]
pub trait AgentBackend: Send + Sync + std::fmt::Debug {
    /// The turn's result, failed turns included (`ClaudeCodeResult::is_error`).
    async fn run(&self, turn: Turn) -> Result<ClaudeCodeResult, CrampetError>;

    /// Runs `turn`, passing each event to `on_event` as it arrives: what a tool-using role (the
    /// Operator) narrates and reads `system/init` from. A backend with no event stream (a test
    /// fake) reports none.
    async fn run_with_events(
        &self,
        turn: Turn,
        on_event: EventHandler,
    ) -> Result<ClaudeCodeResult, CrampetError> {
        let _ = on_event;
        self.run(turn).await
    }
}

#[async_trait]
impl AgentBackend for ClaudeCodeCli {
    async fn run(&self, turn: Turn) -> Result<ClaudeCodeResult, CrampetError> {
        ClaudeCodeCli::run(self, &turn, no_events()).await
    }

    async fn run_with_events(
        &self,
        turn: Turn,
        on_event: EventHandler,
    ) -> Result<ClaudeCodeResult, CrampetError> {
        ClaudeCodeCli::run(self, &turn, on_event).await
    }
}
