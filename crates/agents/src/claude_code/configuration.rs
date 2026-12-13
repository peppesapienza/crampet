//! Which `claude`, which config directory, how it
//! authenticates.

use std::collections::BTreeMap;
use std::fmt;
use std::path::{Path, PathBuf};
use std::time::Duration;

use crampet_primitives::CrampetError;
use crampet_primitives::error::Code;

/// How Crampet runs the `claude` CLI: which executable, which config directory and how it
/// authenticates. The same for every turn. Debug and Display name the variables, never their
/// values (13 §5).
#[derive(Clone, PartialEq, Eq)]
pub struct Configuration {
    pub executable: PathBuf,
    /// `CLAUDE_CONFIG_DIR`; `None` runs on the user's own Claude Code setup (`~/.claude`), the
    /// default (ADR-0017). A directory of its own keeps the user's plugins, skills, settings and
    /// hooks out of the agents, and session transcripts land under it.
    pub config_directory: Option<PathBuf>,
    pub authentication: Authentication,
    /// The agent variables a turn gets on top of the inherited ones (ADR-0017): the login
    /// shell's, the ones set in Crampet, the process's. The authentication's own come after them.
    pub variables: BTreeMap<String, String>,
    /// How long a cancelled turn gets to end after SIGINT before it's terminated.
    pub interrupt_grace_period: Duration,
}

/// Debug and Display name the kind of credential, never its value.
#[derive(Clone, PartialEq, Eq, Hash)]
pub enum Authentication {
    /// An Anthropic API key, under `--bare`: from the agent variables or the Keychain, which come
    /// before the login (ADR-0017).
    ApiKey(String),
    /// Claude Code's standard variables for Bedrock or Vertex (`CLAUDE_CODE_USE_BEDROCK`, the
    /// cloud's region and credentials, …), under `--bare`.
    CloudProvider(BTreeMap<String, String>),
    /// The login Claude Code keeps for the config directory: the user's own Claude subscription
    /// (or Console account). Crampet never sees the token. Runs without `--bare`, which never
    /// reads OAuth (ADR-0012, ADR-0017).
    ClaudeLogin,
}

/// Variables `claude` may inherit from this process: the basics a CLI needs, plus proxy and
/// certificate settings. Everything else (notably a parent Claude Code session's
/// `ANTHROPIC_BASE_URL`, tokens and session ids) is left out.
const INHERITED_VARIABLES: [&str; 17] = [
    "PATH",
    "HOME",
    "TMPDIR",
    "USER",
    "LOGNAME",
    "SHELL",
    "LANG",
    "LC_ALL",
    "LC_CTYPE",
    "HTTPS_PROXY",
    "HTTP_PROXY",
    "NO_PROXY",
    "https_proxy",
    "http_proxy",
    "no_proxy",
    "SSL_CERT_FILE",
    "NODE_EXTRA_CA_CERTS",
];

const AGENT_VARIABLES: [&str; 11] = [
    "ANTHROPIC_API_KEY",
    "CLAUDE_CODE_USE_BEDROCK",
    "CLAUDE_CODE_USE_VERTEX",
    "ANTHROPIC_BEDROCK_BASE_URL",
    "ANTHROPIC_VERTEX_BASE_URL",
    "ANTHROPIC_VERTEX_PROJECT_ID",
    "CLAUDE_CODE_SKIP_BEDROCK_AUTH",
    "CLAUDE_CODE_SKIP_VERTEX_AUTH",
    "CLOUD_ML_REGION",
    "GOOGLE_APPLICATION_CREDENTIALS",
    "GOOGLE_CLOUD_PROJECT",
];

/// AWS's credentials, region and profile; Vertex's per-model regions.
const AGENT_VARIABLE_PREFIXES: [&str; 2] = ["AWS_", "VERTEX_REGION_"];

const SECRET_AGENT_VARIABLES: [&str; 5] = [
    "ANTHROPIC_API_KEY",
    "AWS_ACCESS_KEY_ID",
    "AWS_SECRET_ACCESS_KEY",
    "AWS_SESSION_TOKEN",
    "AWS_BEARER_TOKEN_BEDROCK",
];

/// Whether Claude Code reads `name` to authenticate, so it's taken from the login shell and the
/// process (ADR-0017): its own and its clouds' variables, never the whole environment, which would
/// hand agents every exported token (and a parent session's `ANTHROPIC_BASE_URL`).
pub fn is_agent_variable(name: &str) -> bool {
    AGENT_VARIABLES.contains(&name)
        || AGENT_VARIABLE_PREFIXES
            .iter()
            .any(|prefix| name.starts_with(prefix))
}

/// Whether an agent variable holds a credential, so its value from the login shell or the
/// process isn't shown. Vertex signs in with a credentials file, whose path isn't secret.
pub fn is_secret_agent_variable(name: &str) -> bool {
    SECRET_AGENT_VARIABLES.contains(&name)
}

impl Configuration {
    pub fn new(executable: impl Into<PathBuf>, authentication: Authentication) -> Self {
        Self {
            executable: executable.into(),
            config_directory: None,
            authentication,
            variables: BTreeMap::new(),
            interrupt_grace_period: Duration::from_secs(10),
        }
    }

    /// How a run starts `claude` on this machine: `executable` if the settings name one, else the
    /// one `find_executable` finds, in `config_directory`, with `variables` and the
    /// authentication they and `stored_key` give.
    ///
    /// `environment` is the process's, where `claude` is looked for. `AGENT_BACKEND_UNAVAILABLE`
    /// when `executable` isn't a program or `claude` isn't installed.
    pub fn discover(
        environment: &BTreeMap<String, String>,
        executable: Option<&Path>,
        config_directory: Option<PathBuf>,
        variables: BTreeMap<String, String>,
        stored_key: Option<&str>,
    ) -> Result<Self, CrampetError> {
        let executable = if let Some(path) = executable {
            if !is_executable_file(path) {
                return Err(CrampetError::new(
                    Code::AgentBackendUnavailable,
                    format!("{} isn't a program", path.display()),
                )
                .with_hint(
                    "Choose the `claude` executable in Crampet's settings, or clear the path",
                ));
            }
            path.to_owned()
        } else if let Some(found) = Self::find_executable(environment) {
            found
        } else {
            return Err(CrampetError::new(
                Code::AgentBackendUnavailable,
                "`claude` isn't on PATH or in its usual places",
            )
            .with_hint(
                "Install Claude Code (https://code.claude.com/docs) for `crampet author` and healing",
            ));
        };
        Ok(Self {
            config_directory,
            authentication: Authentication::from_environment(&variables, stored_key),
            variables,
            ..Self::new(executable, Authentication::ClaudeLogin)
        })
    }

    /// `~/Library/Application Support/Crampet/claude` (the platform's data directory elsewhere):
    /// the directory to suggest for keeping the user's own setup out (ADR-0012's default until
    /// ADR-0017).
    pub fn isolated_config_directory() -> Option<PathBuf> {
        directories::BaseDirs::new().map(|dirs| dirs.data_dir().join("Crampet").join("claude"))
    }

    /// Finds `claude` on `PATH`, then in the installer's usual places. On Windows it looks for
    /// `claude.exe` and `claude.cmd` (unverified on a real Windows host: an open item).
    pub fn find_executable(environment: &BTreeMap<String, String>) -> Option<PathBuf> {
        let home = environment
            .get("HOME")
            .map(PathBuf::from)
            .or_else(|| directories::BaseDirs::new().map(|dirs| dirs.home_dir().to_owned()))?;
        let path = environment.get("PATH").map_or_default(String::as_str);
        let directories = std::env::split_paths(path)
            .filter(|directory| !directory.as_os_str().is_empty())
            .chain([
                home.join(".local/bin"),
                home.join(".claude/local"),
                PathBuf::from("/opt/homebrew/bin"),
                PathBuf::from("/usr/local/bin"),
            ]);
        let names: &[&str] = if cfg!(windows) {
            &["claude.exe", "claude.cmd"]
        } else {
            &["claude"]
        };
        directories
            .flat_map(|directory| names.iter().map(move |name| directory.join(name)))
            .find(|candidate| is_executable_file(candidate))
    }

    /// `claude auth login` for the config directory. Interactive (browser sign-in), so the user
    /// runs it in a terminal; the login lands in the Keychain entry for that directory.
    pub fn login_command(&self) -> String {
        let directory = self
            .config_directory
            .as_ref()
            .map_or_else(String::new, |dir| {
                format!(
                    "CLAUDE_CONFIG_DIR={} ",
                    shell_quoted(&dir.to_string_lossy())
                )
            });
        format!(
            "{directory}{} auth login",
            shell_quoted(&self.executable.to_string_lossy())
        )
    }

    /// The child's whole environment: the inherited basics, then the agent variables, then the
    /// authentication's, then `CLAUDE_CONFIG_DIR`.
    pub fn environment(&self, current: &BTreeMap<String, String>) -> BTreeMap<String, String> {
        let mut environment: BTreeMap<String, String> = current
            .iter()
            .filter(|(name, _)| INHERITED_VARIABLES.contains(&name.as_str()))
            .map(|(name, value)| (name.clone(), value.clone()))
            .collect();
        environment.extend(self.variables.clone());
        environment.extend(self.authentication.variables());
        if let Some(directory) = &self.config_directory {
            environment.insert(
                "CLAUDE_CONFIG_DIR".to_owned(),
                directory.to_string_lossy().into_owned(),
            );
        }
        environment
    }
}

impl Authentication {
    /// The authentication a run uses (ADR-0017): Bedrock or Vertex when `environment` (the agent
    /// variables) turns one on, else its `ANTHROPIC_API_KEY`, else `stored_key` (the app's
    /// Keychain), else the Claude login.
    pub fn from_environment(
        environment: &BTreeMap<String, String>,
        stored_key: Option<&str>,
    ) -> Self {
        if CloudProvider::from_environment(environment).is_some() {
            return Self::CloudProvider(
                environment
                    .iter()
                    .filter(|(name, _)| is_agent_variable(name))
                    .map(|(name, value)| (name.clone(), value.clone()))
                    .collect(),
            );
        }
        [
            environment.get("ANTHROPIC_API_KEY").map(String::as_str),
            stored_key,
        ]
        .into_iter()
        .flatten()
        .find(|key| !key.is_empty())
        .map_or(Self::ClaudeLogin, |key| Self::ApiKey(key.to_owned()))
    }

    /// The cloud a `CloudProvider` reaches Claude through; `None` for the other cases.
    pub fn cloud_provider(&self) -> Option<CloudProvider> {
        match self {
            Self::CloudProvider(variables) => CloudProvider::from_environment(variables),
            _ => None,
        }
    }

    pub(crate) fn variables(&self) -> BTreeMap<String, String> {
        match self {
            Self::ApiKey(key) => BTreeMap::from([("ANTHROPIC_API_KEY".to_owned(), key.clone())]),
            Self::CloudProvider(variables) => variables.clone(),
            Self::ClaudeLogin => BTreeMap::new(),
        }
    }

    /// What kind of credential this is, for logs: never the credential.
    pub(crate) fn kind(&self) -> &'static str {
        match self {
            Self::ApiKey(_) => "api key",
            Self::CloudProvider(variables) if variables.contains_key("CLAUDE_CODE_USE_VERTEX") => {
                "vertex"
            }
            Self::CloudProvider(_) => "bedrock",
            Self::ClaudeLogin => "login",
        }
    }

    pub fn is_bare(&self) -> bool {
        !matches!(self, Self::ClaudeLogin)
    }

    /// What to do when a request with this authentication fails.
    pub(crate) fn failure_hint(&self, login_command: &str) -> String {
        match self {
            Self::ApiKey(_) => {
                "Check the API key: it may be wrong or revoked, or its account out of credit"
                    .to_owned()
            }
            Self::CloudProvider(_) => {
                "Check the Bedrock or Vertex settings and credentials".to_owned()
            }
            Self::ClaudeLogin => format!("Sign in again with `{login_command}`"),
        }
    }
}

/// A cloud Claude Code reaches Claude through, turned on by its standard variable.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum CloudProvider {
    Bedrock,
    Vertex,
}

impl CloudProvider {
    pub const ALL: [Self; 2] = [Self::Bedrock, Self::Vertex];

    /// The provider `environment` turns on: `CLAUDE_CODE_USE_BEDROCK` first, then `…_VERTEX`.
    pub fn from_environment(environment: &BTreeMap<String, String>) -> Option<Self> {
        Self::ALL.into_iter().find(|provider| {
            let value = environment
                .get(provider.variable())
                .map_or_default(|value| value.to_lowercase());
            ["1", "true", "yes"].contains(&value.as_str())
        })
    }

    pub fn variable(self) -> &'static str {
        match self {
            Self::Bedrock => "CLAUDE_CODE_USE_BEDROCK",
            Self::Vertex => "CLAUDE_CODE_USE_VERTEX",
        }
    }

    pub fn title(self) -> &'static str {
        match self {
            Self::Bedrock => "Amazon Bedrock",
            Self::Vertex => "Google Vertex AI",
        }
    }
}

impl fmt::Display for Authentication {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::ApiKey(_) => f.write_str(".apiKey(<redacted>)"),
            Self::CloudProvider(variables) => write!(
                f,
                ".cloudProvider({}, <redacted>)",
                swift_array(variables.keys())
            ),
            Self::ClaudeLogin => f.write_str(".claudeLogin"),
        }
    }
}

impl fmt::Debug for Authentication {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        fmt::Display::fmt(self, f)
    }
}

impl fmt::Display for Configuration {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "Configuration(executable: {}, configDirectory: {}, authentication: {}, variables: {})",
            self.executable.display(),
            self.config_directory
                .as_ref()
                .map_or_else(|| "nil".to_owned(), |dir| dir.display().to_string()),
            self.authentication,
            swift_array(self.variables.keys())
        )
    }
}

impl fmt::Debug for Configuration {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        fmt::Display::fmt(self, f)
    }
}

/// `["A", "B"]`, as Swift prints a `[String]`.
fn swift_array<'a>(items: impl Iterator<Item = &'a String>) -> String {
    let items: Vec<String> = items.map(|item| format!("{item:?}")).collect();
    format!("[{}]", items.join(", "))
}

/// Quoted for a POSIX shell: in single quotes, with each `'` closed, escaped and reopened.
fn shell_quoted(text: &str) -> String {
    format!("'{}'", text.replace('\'', r"'\''"))
}

/// Swift's `FileManager.isExecutableFile(atPath:)`: a file with an execute bit (Unix), or any
/// file (Windows, where the name's extension decides).
pub(crate) fn is_executable_file(path: &Path) -> bool {
    let Ok(metadata) = std::fs::metadata(path) else {
        return false;
    };
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        metadata.is_file() && metadata.permissions().mode() & 0o111 != 0
    }
    #[cfg(not(unix))]
    {
        metadata.is_file()
    }
}
