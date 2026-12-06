//! `AgentSignIn.swift`: what the app and `crampet auth` show of how agents authenticate
//! (`Engine::agent_sign_in`). No value holds a key, a token or a secret variable's value.

use std::path::PathBuf;

use crampet_agents::claude_code::LoginStatus;
use crampet_primitives::CrampetError;

/// Where the API key agents would use comes from.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ApiKeySource {
    /// `ANTHROPIC_API_KEY` among the agent variables.
    Environment,
    Keychain,
}

/// Who the login belongs to, for display (ADR-0017).
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct Account {
    pub email: Option<String>,
    /// `Claude Max`.
    pub plan: Option<String>,
}

impl Account {
    /// The email and plan that are known, in that order, for a line of text.
    pub fn details(&self) -> Vec<String> {
        [self.email.clone(), self.plan.clone()]
            .into_iter()
            .flatten()
            .collect()
    }
}

impl From<&LoginStatus> for Account {
    fn from(status: &LoginStatus) -> Self {
        Self {
            email: status.email.clone(),
            plan: status
                .plan
                .as_ref()
                .map(crampet_agents::claude_code::Plan::title),
        }
    }
}

/// What `claude auth status` says about the config directory.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum Login {
    SignedIn(Account),
    SignedOut,
    /// `claude` couldn't answer (not installed, or not a `claude`).
    Unknown,
}

/// What a run would authenticate with, in the sign-in order (ADR-0017).
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum Credential {
    /// Bedrock or Vertex, turned on by an agent variable: its title (`Amazon Bedrock`).
    CloudProvider(String),
    ApiKey(ApiKeySource),
    ClaudeLogin,
    /// No variables, key or login: agents can't run.
    Missing,
}

/// Where an agent variable a run passes to `claude` comes from (ADR-0017).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum VariableSource {
    /// Exported by the user's login shell; read-only here.
    LoginShell,
    /// Set in Settings or with `crampet auth env set`.
    Crampet,
    /// This process's environment, which wins: `ANTHROPIC_API_KEY=… crampet run`.
    Process,
}

/// An agent variable a run passes to `claude` (ADR-0017).
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct AgentVariable {
    pub name: String,
    /// `None` for a secret, whose value is never shown.
    pub value: Option<String>,
    pub is_secret: bool,
    pub source: VariableSource,
}

impl AgentVariable {
    pub fn new(
        name: impl Into<String>,
        value: Option<String>,
        is_secret: bool,
        source: VariableSource,
    ) -> Self {
        Self {
            name: name.into(),
            value: if is_secret { None } else { value },
            is_secret,
            source,
        }
    }

    /// Whether a variable named `name` holds a credential Claude Code reads, so it's kept in the
    /// Keychain however it's set.
    pub fn is_always_secret(name: &str) -> bool {
        crampet_agents::claude_code::is_secret_agent_variable(name)
    }

    /// Whether `name` is one Crampet gives `claude` itself, or one that would break the child.
    pub fn is_reserved(name: &str) -> bool {
        [
            "CLAUDE_CONFIG_DIR",
            "HOME",
            "PATH",
            "SHELL",
            "TMPDIR",
            "USER",
            "LOGNAME",
        ]
        .contains(&name)
    }
}

/// The `claude` agents run.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct ClaudeExecutable {
    pub executable: PathBuf,
    /// `None` when it didn't answer `--version`.
    pub version: Option<String>,
}

/// How agents would authenticate.
#[derive(Debug, Clone, PartialEq)]
pub struct AgentSignIn {
    /// The program the settings name instead of the one on `PATH`, if any.
    pub claude_path: Option<PathBuf>,
    /// The `claude` agents run, or why there's none.
    pub claude: Result<ClaudeExecutable, CrampetError>,
    /// The chosen `CLAUDE_CONFIG_DIR`; `None` is the user's own `~/.claude` (ADR-0017).
    pub config_directory: Option<PathBuf>,
    /// Whether the Keychain holds a key, used or not.
    pub has_stored_key: bool,
    /// The key a run would use, if it uses one.
    pub api_key: Option<ApiKeySource>,
    /// Bedrock or Vertex, when an agent variable turns one on: its title.
    pub cloud_provider: Option<String>,
    /// The agent variable that signs in (`ANTHROPIC_API_KEY`, `CLAUDE_CODE_USE_BEDROCK`), if one
    /// does.
    pub signing_variable: Option<String>,
    pub login: Login,
    /// By name; each once, from the source that wins.
    pub variables: Vec<AgentVariable>,
    /// Why the Keychain's API key couldn't be read, if it couldn't: a key may be saved that this
    /// doesn't see. Secret variables are read only by a run.
    pub keychain_problem: Option<CrampetError>,
}

impl AgentSignIn {
    pub fn credential(&self) -> Credential {
        if let Some(provider) = &self.cloud_provider {
            return Credential::CloudProvider(provider.clone());
        }
        if let Some(source) = self.api_key {
            return Credential::ApiKey(source);
        }
        if matches!(self.login, Login::SignedIn(_)) {
            return Credential::ClaudeLogin;
        }
        Credential::Missing
    }

    /// `~/.claude` when it's the user's own directory, else the chosen one's path.
    pub fn config_directory_name(&self) -> String {
        config_directory_name(self.config_directory.as_ref())
    }
}

/// `~/.claude` for `None`, the user's own directory, else the path.
pub(crate) fn config_directory_name(directory: Option<&PathBuf>) -> String {
    directory.map_or_else(|| "~/.claude".to_owned(), |path| path.display().to_string())
}
