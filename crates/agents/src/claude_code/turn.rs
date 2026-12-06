//! `ClaudeCodeCLI+Turn.swift`: one `claude -p` run and the files it writes.

use std::collections::BTreeMap;
use std::fmt;
use std::path::{Path, PathBuf};

use crampet_primitives::CrampetError;
use crampet_primitives::error::Code;
use uuid::Uuid;

use crate::claude_code::model::ClaudeModel;
use crate::directories::ensure_directory;
use crate::json::{JsonValue, swift_double};

/// One `claude -p` run: a prompt, the role's system prompt and model, the MCP tools it may use,
/// and whether it starts or resumes a conversation.
#[derive(Debug, Clone, PartialEq)]
pub struct Turn {
    pub prompt: String,
    pub conversation: Conversation,
    pub model: Option<ClaudeModel>,
    pub system_prompt: Option<SystemPrompt>,
    /// The only tools the agent gets; Claude Code's built-in tools are always off.
    pub mcp_server: Option<McpServer>,
    /// JSON Schema for a structured final answer (Planner, Triage, Synthesiser pass).
    pub output_schema: Option<String>,
    /// Claude Code's own spending cap for the turn (`--max-budget-usd`).
    pub max_budget_usd: Option<f64>,
    /// Claude Code's own cap on agentic turns (`--max-turns`, accepted but not in `--help`).
    pub max_turns: Option<i64>,
    /// An empty directory for this agent session; the MCP config is written here.
    pub working_directory: PathBuf,
}

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum SystemPrompt {
    /// Replaces Claude Code's default system prompt.
    Replacing(String),
    /// Appended to Claude Code's default system prompt.
    Appending(String),
}

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum Conversation {
    /// A new conversation with this id, so callers know it before `system/init`.
    New(Uuid),
    /// Continues an earlier conversation, e.g. with the answer to `ask_user`.
    Resume(String),
}

/// An MCP server reachable over HTTP with a bearer token, e.g. a Crampet tool session. Debug and
/// Display leave the token out (13 §5).
#[derive(Clone, PartialEq, Eq, Hash)]
pub struct McpServer {
    /// The config key; Claude Code names the tools `mcp__<name>__<tool>`.
    pub name: String,
    pub url: String,
    pub token: String,
}

impl McpServer {
    /// Named `crampet`.
    pub fn new(url: impl Into<String>, token: impl Into<String>) -> Self {
        Self::named("crampet", url, token)
    }

    pub fn named(
        name: impl Into<String>,
        url: impl Into<String>,
        token: impl Into<String>,
    ) -> Self {
        Self {
            name: name.into(),
            url: url.into(),
            token: token.into(),
        }
    }
}

impl fmt::Display for McpServer {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "MCPServer(name: {}, url: {}, token: <redacted>)",
            self.name, self.url
        )
    }
}

impl fmt::Debug for McpServer {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        fmt::Display::fmt(self, f)
    }
}

impl Turn {
    /// A new conversation with no model, system prompt, tools or caps.
    pub fn new(prompt: impl Into<String>, working_directory: impl Into<PathBuf>) -> Self {
        Self {
            prompt: prompt.into(),
            conversation: Conversation::New(Uuid::new_v4()),
            model: None,
            system_prompt: None,
            mcp_server: None,
            output_schema: None,
            max_budget_usd: None,
            max_turns: None,
            working_directory: working_directory.into(),
        }
    }

    /// Where the MCP config (with the bearer token) is written, so the token stays off the
    /// command line.
    pub fn mcp_config_file(&self) -> PathBuf {
        self.working_directory.join(".crampet-mcp.json")
    }

    /// Where `claude`'s stderr is written, for the error when it exits without a result.
    pub fn error_log_file(&self) -> PathBuf {
        self.working_directory.join(".crampet-claude-stderr.log")
    }

    /// Creates the working directory and writes the MCP config into it, owner-only since it
    /// holds the tool session's token. `INTERNAL` when either can't be written.
    pub fn prepare_working_directory(&self) -> Result<(), CrampetError> {
        ensure_directory(&self.working_directory)?;
        let Some(config) = self.mcp_config() else {
            return Ok(());
        };
        let file = self.mcp_config_file();
        let _ = std::fs::remove_file(&file);
        write_owner_only(&file, &config).map_err(|_| {
            CrampetError::new(
                Code::Internal,
                format!("Can't write the MCP config to {}", file.display()),
            )
        })
    }

    /// `{"mcpServers":{"<name>":{"headers":{"Authorization":"Bearer …"},"type":"http","url":…}}}`,
    /// as Foundation writes it (sorted keys, slashes unescaped).
    pub fn mcp_config(&self) -> Option<Vec<u8>> {
        let server = self.mcp_server.as_ref()?;
        let string = |value: &str| JsonValue::String(value.to_owned());
        let headers = BTreeMap::from([(
            "Authorization".to_owned(),
            string(&format!("Bearer {}", server.token)),
        )]);
        let entry = BTreeMap::from([
            ("headers".to_owned(), JsonValue::Object(headers)),
            ("type".to_owned(), string("http")),
            ("url".to_owned(), string(&server.url)),
        ]);
        let servers = BTreeMap::from([(server.name.clone(), JsonValue::Object(entry))]);
        let config = BTreeMap::from([("mcpServers".to_owned(), JsonValue::Object(servers))]);
        Some(JsonValue::Object(config).json_data())
    }

    /// The `claude` arguments for the turn itself; how it authenticates (`--bare`) is the
    /// configuration's. The prompt comes right after `-p`: the options that take several values
    /// would swallow a trailing one.
    ///
    /// `INVALID_ARGS` when the prompt starts with "-" and would parse as an option.
    pub fn arguments(&self) -> Result<Vec<String>, CrampetError> {
        if self.prompt.starts_with('-') {
            return Err(CrampetError::new(
                Code::InvalidArguments,
                "A prompt can't start with \"-\"",
            ));
        }
        let mut arguments: Vec<String> = [
            "-p",
            &self.prompt,
            "--output-format",
            "stream-json",
            "--verbose",
            "--permission-mode",
            "dontAsk",
            "--tools",
            "",
        ]
        .map(str::to_owned)
        .into();
        let mut add = |option: &str, value: String| {
            arguments.push(option.to_owned());
            arguments.push(value);
        };
        match &self.conversation {
            Conversation::New(id) => add("--session-id", id.hyphenated().to_string()),
            Conversation::Resume(id) => add("--resume", id.clone()),
        }
        if let Some(model) = &self.model {
            add("--model", model.as_str().to_owned());
        }
        match &self.system_prompt {
            Some(SystemPrompt::Replacing(text)) => add("--system-prompt", text.clone()),
            Some(SystemPrompt::Appending(text)) => add("--append-system-prompt", text.clone()),
            None => {}
        }
        if let Some(schema) = &self.output_schema {
            add("--json-schema", schema.clone());
        }
        if let Some(usd) = self.max_budget_usd {
            add("--max-budget-usd", swift_double(usd));
        }
        if let Some(turns) = self.max_turns {
            add("--max-turns", turns.to_string());
        }
        arguments.push("--strict-mcp-config".to_owned());
        if let Some(server) = &self.mcp_server {
            arguments.extend([
                "--mcp-config".to_owned(),
                self.mcp_config_file().to_string_lossy().into_owned(),
                "--allowedTools".to_owned(),
                format!("mcp__{}__*", server.name),
            ]);
        }
        Ok(arguments)
    }
}

/// Writes `contents` to a new file only its owner can read (0600). On Windows the file gets the
/// directory's ACL: an open item (13 §10).
fn write_owner_only(file: &Path, contents: &[u8]) -> std::io::Result<()> {
    use std::io::Write;
    let mut options = std::fs::OpenOptions::new();
    options.write(true).create_new(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o600);
    }
    options.open(file)?.write_all(contents)
}
