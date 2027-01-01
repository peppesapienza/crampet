//! How agents authenticate, for the app's Settings, `crampet auth` and
//! `doctor` (ADR-0012, ADR-0017). The key, the secrets, the `claude` path and the config
//! directory are stored here; the Claude login is Claude Code's, which this only starts and reads
//! the status of. No value Engine returns holds the key, the token or a secret.

use std::path::{Component, Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use crampet_agents::AgentBackend;
use crampet_agents::claude_code::Configuration;
use crampet_primitives::error::Code;
use crampet_primitives::{CrampetError, SessionId};
use crampet_projects::config::VariableName;

use crate::Engine;
use crate::claude_setup::ClaudeSetup;
use crate::machine_settings::{AgentVariableSetting, MachineSettings};
use crate::sign_in::{AgentSignIn, AgentVariable};

impl Engine {
    /// Where the `claude` CLI is and how it would authenticate, as `doctor` and a run would find
    /// it. Reads the settings, the Keychain and the login shell, and runs `claude --version` and
    /// `claude auth status` together, so it costs no model request.
    ///
    /// - `previous`: an earlier answer. When `claude` and its config directory are still the
    ///   same, its version and login are taken from it and no process runs: right after the key
    ///   changed.
    /// - `refreshing_shell`: reads the login shell again, for "Check again" after editing
    ///   `~/.zshrc`.
    pub async fn agent_sign_in(
        &self,
        previous: Option<&AgentSignIn>,
        refreshing_shell: bool,
    ) -> AgentSignIn {
        self.claude_setup().state(previous, refreshing_shell).await
    }

    /// The agent variables a run would pass, without running `claude` or reading the API key.
    /// `STORAGE_FAILED` when the settings can't be read.
    pub async fn agent_variables(&self) -> Result<Vec<AgentVariable>, CrampetError> {
        let setup = self.claude_setup();
        let machine = MachineSettings::read(&setup.settings)?;
        Ok(setup
            .variables(&machine, false)
            .await
            .iter()
            .map(crate::claude_setup::ResolvedVariable::shown)
            .collect())
    }

    /// Keeps `key` in the Keychain for agents to authenticate with, unless an agent variable
    /// gives `ANTHROPIC_API_KEY` or a cloud, which come first. `INVALID_ARGS` for an empty key;
    /// `STORAGE_FAILED` when the Keychain refuses.
    pub fn save_api_key(&self, key: &str) -> Result<(), CrampetError> {
        let key = key.trim();
        if key.is_empty() {
            return Err(
                CrampetError::new(Code::InvalidArguments, "The API key is empty")
                    .with_hint("Paste a key from console.anthropic.com"),
            );
        }
        self.adapters().api_keys.save(key)
    }

    /// Forgets the key in the Keychain; agents then use the Claude login. `STORAGE_FAILED` when
    /// the Keychain refuses.
    pub fn remove_api_key(&self) -> Result<(), CrampetError> {
        self.adapters().api_keys.remove()
    }

    /// Makes agents run `path` instead of the `claude` found on `PATH`; `None` goes back to
    /// finding it. `AGENT_BACKEND_UNAVAILABLE` when `path` isn't a program; `STORAGE_FAILED` when
    /// the settings can't be written.
    pub fn set_claude_path(&self, path: Option<&Path>) -> Result<(), CrampetError> {
        if let Some(path) = path {
            Configuration::discover(
                self.environment(),
                Some(path),
                None,
                std::collections::BTreeMap::new(),
                None,
            )?;
        }
        MachineSettings::update(&self.configuration().settings(), |settings| {
            settings.claude_path = path.map(|path| path.display().to_string());
        })
    }

    /// Makes agents run with `directory` as `CLAUDE_CONFIG_DIR`, which has a login of its own;
    /// `None` goes back to the user's own `~/.claude` (ADR-0017). Neither login is signed out.
    /// `INVALID_ARGS` when `directory` is a file; `STORAGE_FAILED` when the settings can't be
    /// written.
    pub fn set_claude_config_directory(
        &self,
        directory: Option<&Path>,
    ) -> Result<(), CrampetError> {
        if let Some(directory) = directory
            && directory.exists()
            && !directory.is_dir()
        {
            return Err(CrampetError::new(
                Code::InvalidArguments,
                format!("{} is a file, not a directory", directory.display()),
            )
            .with_hint("Choose a folder; Claude Code creates what it needs in it"));
        }
        // Choosing `~/.claude` itself is the default: with `CLAUDE_CONFIG_DIR` set, even to it,
        // Claude Code keeps the login under another Keychain item and reads as signed out.
        let own = directories::BaseDirs::new().map(|dirs| dirs.home_dir().join(".claude"));
        let chosen = directory
            .filter(|directory| {
                own.as_deref()
                    .is_none_or(|own| !same_directory(directory, own))
            })
            .map(standardized);
        MachineSettings::update(&self.configuration().settings(), |settings| {
            settings.claude_config_directory = chosen.map(|path| path.display().to_string());
        })
    }

    /// The directory to suggest for keeping the user's own Claude Code setup out of the agents.
    pub fn isolated_claude_config_directory(&self) -> Option<PathBuf> {
        Configuration::isolated_config_directory()
    }

    /// Sets an agent variable, replacing one of the same name (ADR-0017). A secret's value goes
    /// to the Keychain and is never shown or logged; anything else is kept in the settings. A
    /// credential Claude Code reads (`ANTHROPIC_API_KEY`) is always a secret.
    ///
    /// `INVALID_ARGS` for a name that isn't a variable's or an empty value; `STORAGE_FAILED`
    /// when the Keychain or the settings refuse.
    pub fn set_agent_variable(
        &self,
        name: &str,
        value: &str,
        is_secret: bool,
    ) -> Result<(), CrampetError> {
        let name = name.trim_matches(' ');
        if !name.is_variable_name() {
            return Err(CrampetError::new(
                Code::InvalidArguments,
                format!("`{name}` isn't a variable name"),
            )
            .with_hint(
                "Use letters, digits and underscores, not starting with a digit: AWS_REGION",
            ));
        }
        if AgentVariable::is_reserved(name) {
            let hint = if name == "CLAUDE_CONFIG_DIR" {
                "Choose the login directory instead: crampet auth config-dir <dir>".to_owned()
            } else {
                format!("Crampet passes {name} to agents itself")
            };
            return Err(CrampetError::new(
                Code::InvalidArguments,
                format!("Agents can't be given their own {name}"),
            )
            .with_hint(hint));
        }
        if value.is_empty() {
            return Err(
                CrampetError::new(Code::InvalidArguments, format!("{name} has no value"))
                    .with_hint("Give it one, or remove the variable"),
            );
        }
        let is_secret = is_secret || AgentVariable::is_always_secret(name);
        let secrets = &self.adapters().agent_secrets;
        if is_secret {
            secrets.save(value, name)?;
        } else {
            secrets.remove(name)?;
        }
        MachineSettings::update(&self.configuration().settings(), |settings| {
            let variables = settings.agent_variables.get_or_insert_with(Vec::new);
            let variable = AgentVariableSetting {
                name: name.to_owned(),
                value: (!is_secret).then(|| value.to_owned()),
                secret: is_secret,
            };
            match variables.iter_mut().find(|set| set.name == name) {
                Some(set) => *set = variable,
                None => variables.push(variable),
            }
        })
    }

    /// Removes an agent variable set in Crampet; one it doesn't have is fine. A variable of the
    /// same name from the login shell or the process is then used, if there's one.
    /// `STORAGE_FAILED` when the Keychain or the settings refuse.
    pub fn remove_agent_variable(&self, name: &str) -> Result<(), CrampetError> {
        self.adapters().agent_secrets.remove(name)?;
        MachineSettings::update(&self.configuration().settings(), |settings| {
            if let Some(variables) = settings.agent_variables.as_mut() {
                variables.retain(|variable| variable.name != name);
            }
        })
    }

    /// Signs in to Claude Code with the user's Claude account, in the chosen config directory:
    /// Claude Code opens the browser and this returns once the user has finished there. Dropping
    /// the future stops it. `TIMEOUT` when it isn't finished in 10 minutes;
    /// `AGENT_BACKEND_UNAVAILABLE` when `claude` can't run or the sign-in fails.
    pub async fn sign_in_with_claude(&self) -> Result<(), CrampetError> {
        self.claude_setup()
            .login_cli()?
            .sign_in(Duration::from_secs(600))
            .await
            .map(drop)
    }

    /// Signs out of the login in the chosen config directory: with `~/.claude`, that's the
    /// user's own `claude` login too.
    pub async fn sign_out_of_claude(&self) -> Result<(), CrampetError> {
        self.claude_setup().login_cli()?.sign_out().await
    }

    /// `claude auth login` for the chosen config directory, to run in a terminal.
    pub fn claude_login_command(&self) -> Result<String, CrampetError> {
        Ok(self
            .claude_setup()
            .login_cli()?
            .configuration
            .login_command())
    }

    /// Sends one minimal request with the authentication a run would use, because a login that
    /// `auth status` reports can still have expired (ADR-0012). Costs a fraction of a cent.
    /// `AGENT_BACKEND_UNAVAILABLE` with what to do (sign in, check the key); `TIMEOUT`.
    pub async fn test_agent_sign_in(&self) -> Result<(), CrampetError> {
        self.claude_setup()
            .cli()
            .await?
            .check_authentication(Duration::from_secs(90))
            .await
            .map(drop)
    }

    /// The backend the agents run on: the adapters' (a test's), else `claude` as configured.
    pub(crate) async fn agent_backend(&self) -> Result<Arc<dyn AgentBackend>, CrampetError> {
        if let Some(agents) = &self.adapters().agents {
            tracing::debug!(backend = "adapter", "agent backend chosen");
            return Ok(Arc::clone(agents));
        }
        let cli = self.claude_setup().cli().await?;
        tracing::debug!(backend = "claude", "agent backend chosen");
        Ok(Arc::new(cli))
    }

    /// Holds the working directories of a session's agents.
    pub(crate) fn agent_scratch(&self, session: &SessionId) -> PathBuf {
        self.configuration()
            .store
            .join("agents")
            .join(session.to_string())
    }

    pub(crate) fn claude_setup(&self) -> ClaudeSetup {
        let adapters = self.adapters();
        ClaudeSetup {
            environment: self.environment().clone(),
            settings: self.configuration().settings(),
            api_keys: Arc::clone(&adapters.api_keys),
            secrets: Arc::clone(&adapters.agent_secrets),
            login_shell: Arc::clone(&adapters.login_shell),
        }
    }
}

/// Whether both name one directory, symbolic links resolved where they exist.
fn same_directory(a: &Path, b: &Path) -> bool {
    let resolved = |path: &Path| std::fs::canonicalize(path).unwrap_or_else(|_| standardized(path));
    resolved(a) == resolved(b)
}

/// With `.` and `..` resolved, as `standardizedFileURL` does.
fn standardized(path: &Path) -> PathBuf {
    let mut result = PathBuf::new();
    for component in path.components() {
        match component {
            Component::CurDir => {}
            Component::ParentDir => {
                result.pop();
            }
            other => result.push(other),
        }
    }
    result
}

#[cfg(all(test, unix))]
mod tests;
