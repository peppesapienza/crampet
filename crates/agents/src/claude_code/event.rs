use std::collections::BTreeMap;
use std::fmt;

use crate::claude_code::model::ClaudeModel;
use crate::claude_code::result::{ClaudeCodeResult, open_set};
use crate::json::JsonValue;

/// One line of `claude --output-format stream-json`, reduced to what Crampet uses. Decoded with
/// `ClaudeCodeEvent::from_line`.
///
/// Decoding is tolerant: unknown message types, unknown fields and lines that aren't JSON (Claude
/// Code prints a few warnings on stdout) become `Other`, so a newer CLI doesn't break a turn.
#[derive(Debug, Clone, PartialEq)]
pub enum ClaudeCodeEvent {
    /// `system/init`: the session is set up; the MCP servers' status is known.
    Started(Session),
    /// An assistant message: text, tool calls, thinking.
    Assistant(Vec<Content>),
    /// Tool results fed back to the model (a `user` message).
    ToolResults(Vec<ToolResult>),
    /// `system/api_retry`: the API call failed and Claude Code is retrying.
    Retrying {
        attempt: Option<i64>,
        error: Option<String>,
    },
    /// `result`: the turn is over.
    Finished(ClaudeCodeResult),
    /// Anything else, as `type` or `type/subtype` (or the raw line if it isn't JSON).
    Other(String),
}

/// A block of an assistant message.
#[derive(Debug, Clone, PartialEq)]
pub enum Content {
    Text(String),
    Thinking(String),
    /// A tool call with its arguments.
    ToolUse {
        id: String,
        name: String,
        input: JsonValue,
    },
}

/// A tool's answer to a `ToolUse`.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct ToolResult {
    pub tool_use_id: String,
    pub is_error: bool,
    /// The result's text blocks, joined.
    pub text: String,
}

/// What `system/init` reports about the session.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Session {
    pub id: String,
    pub model: Option<ClaudeModel>,
    pub version: Option<String>,
    /// Every tool the model can call, e.g. `mcp__crampet__observe`.
    pub tools: Vec<String>,
    pub mcp_servers: BTreeMap<String, McpServerStatus>,
    pub capabilities: Vec<String>,
    /// Loaded plugins by name; with Crampet's own config directory only Claude Code's built-in
    /// ones.
    pub plugins: Vec<String>,
    /// Where the API key came from (`ANTHROPIC_API_KEY`, `none`, …).
    pub api_key_source: Option<String>,
}

impl Session {
    pub fn is_connected(&self, name: &str) -> bool {
        self.mcp_servers.get(name) == Some(&McpServerStatus::CONNECTED)
    }
}

open_set!(
    /// An MCP server's connection status. Open-ended: a newer Claude Code may report others.
    McpServerStatus {
        CONNECTED => "connected",
        FAILED => "failed",
        NEEDS_AUTH => "needs-auth",
        PENDING => "pending",
    }
);

impl fmt::Display for ClaudeCodeEvent {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        fmt::Debug::fmt(self, f)
    }
}
