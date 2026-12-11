//! `ClaudeSetup.swift`: where `claude` is and how it authenticates, from the settings, the
//! Keychain, the login shell and the environment; shared by Engine's use cases and `doctor`
//! (ADR-0017).

use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::path::PathBuf;
use std::sync::Arc;

use crampet_agents::claude_code::{
    Authentication, ClaudeCodeCli, Configuration, is_agent_variable, is_secret_agent_variable,
};
use crampet_agents::{AgentSecretStore, ApiKeyStore, KeyStoreName, LoginShellReading};
use crampet_primitives::CrampetError;
use crampet_primitives::error::Code;
use crampet_processes::ProcessRunner;

use crate::machine_settings::MachineSettings;
use crate::sign_in::{Account, VariableSource};
use crate::sign_in::{AgentSignIn, AgentVariable, ApiKeySource, ClaudeExecutable, Login};

#[derive(Clone)]
pub(crate) struct ClaudeSetup {
    pub(crate) environment: BTreeMap<String, String>,
    pub(crate) settings: PathBuf,
    pub(crate) api_keys: Arc<dyn ApiKeyStore>,
    pub(crate) secrets: Arc<dyn AgentSecretStore>,
    pub(crate) login_shell: Arc<dyn LoginShellReading>,
}

/// An agent variable as the sources give it: a secret set in Crampet has no value until a run
/// reads it from the Keychain.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct ResolvedVariable {
    pub(crate) name: String,
    pub(crate) value: Option<String>,
    pub(crate) is_secret: bool,
    pub(crate) source: VariableSource,
}

impl ResolvedVariable {
    pub(crate) fn shown(&self) -> AgentVariable {
        AgentVariable::new(
            self.name.clone(),
            self.value.clone(),
            self.is_secret,
            self.source,
        )
    }
}

impl ClaudeSetup {
    /// The agent variables in `machine`, the login shell and the process, each from the source
    /// that wins: the process, then the ones set in Crampet, then the login shell. Reads no
    /// secret from the Keychain, so listing them never prompts.
    pub(crate) async fn variables(
        &self,
        machine: &MachineSettings,
        refreshing_shell: bool,
    ) -> Vec<ResolvedVariable> {
        let shell = self.login_shell.agent_variables(refreshing_shell).await;
        let set: Vec<ResolvedVariable> = machine
            .agent_variables
            .iter()
            .flatten()
            .map(|variable| ResolvedVariable {
                name: variable.name.clone(),
                value: if variable.secret {
                    None
                } else {
                    variable.value.clone()
                },
                // An older entry may hold a credential in plain text; it's still shown as one.
                is_secret: variable.secret || is_secret_agent_variable(&variable.name),
                source: VariableSource::Crampet,
            })
            .collect();
        let listed = |variables: &BTreeMap<String, String>, source| {
            variables
                .iter()
                .map(|(name, value)| ResolvedVariable {
                    name: name.clone(),
                    value: Some(value.clone()),
                    is_secret: is_secret_agent_variable(name),
                    source,
                })
                .collect::<Vec<_>>()
        };
        let process: BTreeMap<String, String> = self
            .environment
            .iter()
            .filter(|(name, _)| is_agent_variable(name))
            .map(|(name, value)| (name.clone(), value.clone()))
            .collect();
        let mut resolved: HashMap<String, ResolvedVariable> = HashMap::new();
        for variable in listed(&shell, VariableSource::LoginShell)
            .into_iter()
            .chain(set.iter().cloned())
            .chain(listed(&process, VariableSource::Process))
        {
            resolved.insert(variable.name.clone(), variable);
        }
        // Crampet's in the order they were added, then the others by name.
        let added: Vec<String> = set.iter().map(|variable| variable.name.clone()).collect();
        let others: BTreeSet<String> = resolved
            .keys()
            .filter(|name| !added.contains(name))
            .cloned()
            .collect();
        added
            .into_iter()
            .chain(others)
            .filter_map(|name| resolved.remove(&name))
            .collect()
    }

    /// The variables as a run passes them, with the secrets set in Crampet read from the
    /// Keychain. `STORAGE_FAILED` when the Keychain won't give one: a run without it would fail
    /// further on, or sign in some other way than the user set up.
    pub(crate) fn environment(
        &self,
        variables: &[ResolvedVariable],
    ) -> Result<BTreeMap<String, String>, CrampetError> {
        variables
            .iter()
            .map(|variable| {
                let value = match &variable.value {
                    Some(value) => value.clone(),
                    None => self.secret(&variable.name)?,
                };
                Ok((variable.name.clone(), value))
            })
            .collect()
    }

    fn secret(&self, name: &str) -> Result<String, CrampetError> {
        let value = self.secrets.value(name).map_err(|error| {
            CrampetError::new(
                Code::StorageFailed,
                format!(
                    "Can't read {name} from {}: {error}",
                    KeyStoreName::CURRENT.name
                ),
            )
            .with_hint(format!(
                "Unlock {} and allow Crampet, or set {name} again",
                KeyStoreName::CURRENT.name
            ))
        })?;
        value.ok_or_else(|| {
            CrampetError::new(
                Code::StorageFailed,
                format!("{name} is missing from {}", KeyStoreName::CURRENT.name),
            )
            .with_hint(format!("Set {name} again, or remove it"))
        })
    }

    /// How a run starts `claude`: the settings' path or the one found, in the chosen config
    /// directory, with the agent variables and the authentication they give, else the Keychain's
    /// key, else the Claude login. The Keychain's key is read only when the variables have
    /// neither, so a CI run never asks for it. A key that can't be read counts as having none (a
    /// denied prompt shouldn't stop a Claude login from working); Settings says why.
    ///
    /// `STORAGE_FAILED` when a secret variable can't be read.
    pub(crate) async fn configuration(&self) -> Result<Configuration, CrampetError> {
        let machine = MachineSettings::read(&self.settings)?;
        let variables = self.environment(&self.variables(&machine, false).await)?;
        let uses_variables =
            Authentication::from_environment(&variables, None) != Authentication::ClaudeLogin;
        let stored = if uses_variables {
            None
        } else {
            self.api_keys.key().ok().flatten()
        };
        Configuration::discover(
            &self.environment,
            machine.claude_executable().as_deref(),
            machine.config_directory(),
            variables,
            stored.as_deref(),
        )
    }

    pub(crate) async fn cli(&self) -> Result<ClaudeCodeCli, CrampetError> {
        Ok(self.cli_on(self.configuration().await?))
    }

    fn cli_on(&self, configuration: Configuration) -> ClaudeCodeCli {
        ClaudeCodeCli::with_runner(
            configuration,
            ProcessRunner::default(),
            self.environment.clone(),
        )
    }

    /// `claude` always on the Claude login, with no agent variables: for signing in and out and
    /// the login's status, which a key doesn't change.
    pub(crate) fn login_cli(&self) -> Result<ClaudeCodeCli, CrampetError> {
        self.login_cli_for(&MachineSettings::read(&self.settings)?)
    }

    fn login_cli_for(&self, machine: &MachineSettings) -> Result<ClaudeCodeCli, CrampetError> {
        let executable = Configuration::discover(
            &self.environment,
            machine.claude_executable().as_deref(),
            None,
            BTreeMap::new(),
            None,
        )?
        .executable;
        Ok(self.cli_on(Configuration {
            config_directory: machine.config_directory(),
            ..Configuration::new(executable, Authentication::ClaudeLogin)
        }))
    }

    pub(crate) async fn state(
        &self,
        previous: Option<&AgentSignIn>,
        refreshing_shell: bool,
    ) -> AgentSignIn {
        let machine = MachineSettings::read(&self.settings);
        let current = machine.clone().unwrap_or_default();
        // `claude` needs only the settings, so it runs while the login shell is read.
        let found = self.claude(previous, &machine);
        let resolved = async {
            if machine.is_ok() {
                self.variables(&current, refreshing_shell).await
            } else {
                Vec::new()
            }
        };
        let ((claude, login), resolved) = tokio::join!(found, resolved);
        // Which credential signs in needs only whether a secret is set, not its value.
        let shown: BTreeMap<String, String> = resolved
            .iter()
            .map(|variable| {
                let value = variable.value.clone().unwrap_or_else(|| "set".to_owned());
                (variable.name.clone(), value)
            })
            .collect();
        let authentication = Authentication::from_environment(&shown, None);

        let (stored, keychain_problem) = match self.api_keys.key() {
            Ok(stored) => (stored, None),
            // Already a `CrampetError`, which `CrampetError(wrapping:)` keeps as it is.
            Err(error) => (None, Some(error)),
        };
        let has_stored_key = stored.as_ref().is_some_and(|key| !key.is_empty());
        let (api_key, signing_variable) = match &authentication {
            Authentication::ApiKey(_) => (
                Some(ApiKeySource::Environment),
                Some("ANTHROPIC_API_KEY".to_owned()),
            ),
            Authentication::CloudProvider(_) => (
                None,
                authentication
                    .cloud_provider()
                    .map(|provider| provider.variable().to_owned()),
            ),
            Authentication::ClaudeLogin => (has_stored_key.then_some(ApiKeySource::Keychain), None),
        };
        AgentSignIn {
            claude_path: current.claude_executable(),
            claude,
            config_directory: current.config_directory(),
            has_stored_key,
            api_key,
            cloud_provider: authentication
                .cloud_provider()
                .map(|provider| provider.title().to_owned()),
            signing_variable,
            login,
            variables: resolved.iter().map(ResolvedVariable::shown).collect(),
            keychain_problem,
        }
    }

    /// What `previous` found of `claude` and its login, when the settings it was found with
    /// haven't changed; else what `probe` finds.
    async fn claude(
        &self,
        previous: Option<&AgentSignIn>,
        machine: &Result<MachineSettings, CrampetError>,
    ) -> (Result<ClaudeExecutable, CrampetError>, Login) {
        if let (Some(previous), Ok(current)) = (previous, machine)
            && previous.claude_path == current.claude_executable()
            && previous.config_directory == current.config_directory()
        {
            return (previous.claude.clone(), previous.login.clone());
        }
        self.probe(machine).await
    }

    /// Runs `claude --version` and `claude auth status` together.
    async fn probe(
        &self,
        machine: &Result<MachineSettings, CrampetError>,
    ) -> (Result<ClaudeExecutable, CrampetError>, Login) {
        let cli = match machine {
            Ok(machine) => self.login_cli_for(machine),
            Err(error) => Err(error.clone()),
        };
        let cli = match cli {
            Ok(cli) => cli,
            Err(error) => {
                return (Err(error), Login::Unknown);
            }
        };
        let (version, status) = tokio::join!(cli.version(), cli.login_status());
        let claude = ClaudeExecutable {
            executable: cli.configuration.executable.clone(),
            version: version.ok(),
        };
        let login = match status {
            Ok(status) if status.is_logged_in => Login::SignedIn(Account::from(&status)),
            Ok(_) => Login::SignedOut,
            Err(_) => Login::Unknown,
        };
        (Ok(claude), login)
    }
}
