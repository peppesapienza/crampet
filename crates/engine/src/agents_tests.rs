//! `EngineAgentsTests.swift`: how agents authenticate, through the use cases Settings calls, with
//! a fake `claude` script, a Keychain in memory and a fake login shell. Unit tests, as Swift's
//! were `@testable`: they read `ClaudeSetup::configuration`. Unix only: the fake is a shell
//! script.

use std::collections::{BTreeMap, HashMap};
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, PoisonError};

use async_trait::async_trait;
use crampet_agents::claude_code::Authentication;
use crampet_agents::{AgentSecretStore, ApiKeyStore, LoginShellReading};
use crampet_primitives::CrampetError;
use crampet_primitives::error::Code;
use crampet_projects::config::Container;
use crampet_projects::{XcodeApp, XcodeProjectReader};

use crate::sign_in::{Account, AgentVariable, ApiKeySource, Credential, Login, VariableSource};
use crate::{Adapters, Engine, EngineConfiguration};

fn signed_in() -> Login {
    Login::SignedIn(Account {
        email: Some("me@example.com".to_owned()),
        plan: Some("Claude Max".to_owned()),
    })
}

fn folder() -> PathBuf {
    let folder = std::env::temp_dir().join(format!(
        "crampet-engine-agents-{}",
        uuid::Uuid::new_v4().to_string().to_uppercase()
    ));
    std::fs::create_dir_all(&folder).unwrap();
    folder
}

/// A `claude` that answers `--version` and keeps one login per config directory: a `login` file
/// in `CLAUDE_CONFIG_DIR`, or beside it for the user's own (`~/.claude`), written and removed on
/// `auth login` and `auth logout`.
fn fake_claude(signed_in: bool) -> PathBuf {
    let folder = folder();
    let script = folder.join("claude");
    std::fs::write(
        &script,
        r#"#!/bin/sh
login="${CLAUDE_CONFIG_DIR:-$(dirname "$0")}/login"
case "$1 $2" in
  "--version ") echo "2.1.289 (Claude Code)" ;;
  "auth login") touch "$login" ;;
  "auth logout") rm -f "$login" ;;
  "auth status")
    if [ -e "$login" ]; then
      echo '{"loggedIn":true,"authMethod":"claude.ai","email":"me@example.com","subscriptionType":"max"}'
    else echo '{"loggedIn":false,"authMethod":"none"}'; fi ;;
esac
"#,
    )
    .unwrap();
    std::fs::set_permissions(&script, std::fs::Permissions::from_mode(0o755)).unwrap();
    if signed_in {
        std::fs::write(folder.join("login"), "").unwrap();
    }
    script
}

fn locked() -> CrampetError {
    CrampetError::new(Code::StorageFailed, "The Keychain is locked")
}

fn lock<T>(mutex: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

/// An `ApiKeyStore` in memory, counting reads.
#[derive(Debug, Clone, Default)]
struct MemoryApiKeyStore(Arc<Mutex<(Option<String>, usize)>>);

impl MemoryApiKeyStore {
    fn new(key: Option<&str>) -> Self {
        Self(Arc::new(Mutex::new((key.map(str::to_owned), 0))))
    }

    fn stored(&self) -> Option<String> {
        lock(&self.0).0.clone()
    }

    fn reads(&self) -> usize {
        lock(&self.0).1
    }
}

impl ApiKeyStore for MemoryApiKeyStore {
    fn key(&self) -> Result<Option<String>, CrampetError> {
        let mut state = lock(&self.0);
        state.1 += 1;
        Ok(state.0.clone())
    }

    fn save(&self, key: &str) -> Result<(), CrampetError> {
        lock(&self.0).0 = Some(key.to_owned());
        Ok(())
    }

    fn remove(&self) -> Result<(), CrampetError> {
        lock(&self.0).0 = None;
        Ok(())
    }
}

/// A Keychain that refuses every read, as a locked one or a denied prompt does.
#[derive(Debug)]
struct FailingApiKeyStore;

impl ApiKeyStore for FailingApiKeyStore {
    fn key(&self) -> Result<Option<String>, CrampetError> {
        Err(locked())
    }

    fn save(&self, _: &str) -> Result<(), CrampetError> {
        Err(locked())
    }

    fn remove(&self) -> Result<(), CrampetError> {
        Ok(())
    }
}

/// An `AgentSecretStore` in memory; a locked one throws on every read.
#[derive(Debug, Clone, Default)]
struct MemoryAgentSecretStore {
    values: Arc<Mutex<HashMap<String, String>>>,
    reads: Arc<Mutex<usize>>,
    is_locked: bool,
}

impl MemoryAgentSecretStore {
    fn holding(values: HashMap<String, String>, is_locked: bool) -> Self {
        Self {
            values: Arc::new(Mutex::new(values)),
            reads: Arc::default(),
            is_locked,
        }
    }

    fn stored(&self) -> HashMap<String, String> {
        lock(&self.values).clone()
    }

    fn reads(&self) -> usize {
        *lock(&self.reads)
    }
}

impl AgentSecretStore for MemoryAgentSecretStore {
    fn value(&self, name: &str) -> Result<Option<String>, CrampetError> {
        *lock(&self.reads) += 1;
        if self.is_locked {
            return Err(locked());
        }
        Ok(lock(&self.values).get(name).cloned())
    }

    fn save(&self, value: &str, name: &str) -> Result<(), CrampetError> {
        lock(&self.values).insert(name.to_owned(), value.to_owned());
        Ok(())
    }

    fn remove(&self, name: &str) -> Result<(), CrampetError> {
        lock(&self.values).remove(name);
        Ok(())
    }
}

/// A login shell exporting its variables, counting how often it's read afresh.
#[derive(Debug, Clone, Default)]
struct FakeLoginShell(Arc<Mutex<(BTreeMap<String, String>, usize)>>);

impl FakeLoginShell {
    fn exporting(variables: &[(&str, &str)]) -> Self {
        let shell = Self::default();
        shell.export(variables);
        shell
    }

    fn export(&self, variables: &[(&str, &str)]) {
        lock(&self.0).0 = strings(variables);
    }

    fn refreshes(&self) -> usize {
        lock(&self.0).1
    }
}

#[async_trait]
impl LoginShellReading for FakeLoginShell {
    async fn agent_variables(&self, refresh: bool) -> BTreeMap<String, String> {
        let mut state = lock(&self.0);
        if refresh {
            state.1 += 1;
        }
        state.0.clone()
    }
}

#[derive(Debug)]
struct NoXcode;

#[async_trait]
impl XcodeProjectReader for NoXcode {
    async fn schemes(&self, _: &Container, _: &Path) -> Result<Vec<String>, CrampetError> {
        Ok(Vec::new())
    }

    async fn apps(&self, _: &str, _: &Container, _: &Path) -> Result<Vec<XcodeApp>, CrampetError> {
        Ok(Vec::new())
    }
}

fn strings(pairs: &[(&str, &str)]) -> BTreeMap<String, String> {
    pairs
        .iter()
        .map(|(name, value)| ((*name).to_owned(), (*value).to_owned()))
        .collect()
}

/// What an engine is made with; `Default` is no `claude`, no key and an empty shell.
#[derive(Default)]
struct Setup<'a> {
    claude: Option<PathBuf>,
    environment: &'a [(&'a str, &'a str)],
    key: Option<&'a str>,
    secrets: MemoryAgentSecretStore,
    shell: FakeLoginShell,
}

fn engine(setup: Setup<'_>) -> (Engine, MemoryApiKeyStore) {
    let keys = MemoryApiKeyStore::new(setup.key);
    let mut environment = strings(&[("PATH", "/bin:/usr/bin")]);
    environment.extend(strings(setup.environment));
    let engine = Engine::with_adapters(
        EngineConfiguration::new(folder().join("store"), environment),
        Adapters::none(NoXcode).with_agent_stores(keys.clone(), setup.secrets, setup.shell),
    );
    if let Some(claude) = &setup.claude {
        engine.set_claude_path(Some(claude)).unwrap();
    }
    (engine, keys)
}

fn with_claude(signed_in: bool) -> Setup<'static> {
    Setup {
        claude: Some(fake_claude(signed_in)),
        ..Setup::default()
    }
}

fn variable(name: &str, value: Option<&str>, source: VariableSource) -> AgentVariable {
    AgentVariable::new(name, value.map(str::to_owned), value.is_none(), source)
}

fn settings_text(engine: &Engine) -> String {
    std::fs::read_to_string(engine.configuration().settings()).unwrap()
}

async fn authentication(engine: &Engine) -> Authentication {
    engine
        .claude_setup()
        .configuration()
        .await
        .unwrap()
        .authentication
}

#[tokio::test]
async fn a_login_alone_is_what_agents_use() {
    let (engine, _) = engine(with_claude(true));
    let state = engine.agent_sign_in(None, false).await;
    assert_eq!(state.login, signed_in());
    assert!(state.api_key.is_none() && !state.has_stored_key);
    assert_eq!(state.credential(), Credential::ClaudeLogin);
    let claude = state.claude.clone().unwrap();
    assert_eq!(claude.version.as_deref(), Some("2.1.289"));
    assert_eq!(state.claude_path, Some(claude.executable));
}

#[tokio::test]
async fn the_keychains_key_comes_before_the_login() {
    let (engine, keys) = engine(with_claude(true));
    engine.save_api_key("  sk-ant-test\n").unwrap();
    assert_eq!(keys.stored().as_deref(), Some("sk-ant-test"));
    let state = engine.agent_sign_in(None, false).await;
    assert_eq!(
        state.credential(),
        Credential::ApiKey(ApiKeySource::Keychain)
    );
    assert!(state.has_stored_key);
    assert_eq!(state.login, signed_in(), "kept, to go back to");

    engine.remove_api_key().unwrap();
    let state = engine.agent_sign_in(None, false).await;
    assert_eq!(state.credential(), Credential::ClaudeLogin);
    assert!(!state.has_stored_key);
}

#[tokio::test]
async fn the_environments_key_comes_before_the_keychains() {
    let (engine, _) = engine(Setup {
        environment: &[("ANTHROPIC_API_KEY", "sk-ant-env")],
        key: Some("sk-ant-kc"),
        ..with_claude(false)
    });
    let state = engine.agent_sign_in(None, false).await;
    assert_eq!(
        state.credential(),
        Credential::ApiKey(ApiKeySource::Environment)
    );
    assert!(state.has_stored_key);
    assert_eq!(state.login, Login::SignedOut);
}

#[tokio::test]
async fn neither_a_key_nor_a_login_means_no_credential() {
    let (engine, _) = engine(with_claude(false));
    assert_eq!(
        engine.agent_sign_in(None, false).await.credential(),
        Credential::Missing
    );
}

#[tokio::test]
async fn an_empty_key_is_refused() {
    let (engine, keys) = engine(Setup::default());
    let error = engine.save_api_key(" \n").unwrap_err();
    assert_eq!(error.code, Code::InvalidArguments);
    assert_eq!(keys.stored(), None);
}

#[tokio::test]
async fn a_claude_path_is_kept_until_cleared() {
    let (engine, _) = engine(Setup::default());
    let script = fake_claude(true);
    engine.set_claude_path(Some(&script)).unwrap();
    assert_eq!(
        engine.agent_sign_in(None, false).await.claude_path,
        Some(script)
    );
    engine.set_claude_path(None).unwrap();
    assert_eq!(engine.agent_sign_in(None, false).await.claude_path, None);
}

#[tokio::test]
async fn a_claude_path_that_isnt_a_program_is_refused() {
    let (engine, _) = engine(Setup::default());
    let error = engine
        .set_claude_path(Some(Path::new("/nowhere/claude")))
        .unwrap_err();
    assert_eq!(error.code, Code::AgentBackendUnavailable);
    assert_eq!(error.message, "/nowhere/claude isn't a program");
}

#[tokio::test]
async fn a_claude_path_that_went_away_is_reported() {
    let script = fake_claude(true);
    let (engine, _) = engine(Setup {
        claude: Some(script.clone()),
        ..Setup::default()
    });
    std::fs::remove_file(&script).unwrap();
    let state = engine.agent_sign_in(None, false).await;
    let error = state.claude.clone().unwrap_err();
    assert_eq!(error.code, Code::AgentBackendUnavailable);
    assert_eq!(state.login, Login::Unknown);
    assert_eq!(
        state.claude_path,
        Some(script),
        "so Settings can show it and clear it"
    );
}

#[tokio::test]
async fn signing_in_and_out_changes_the_login() {
    let (engine, _) = engine(with_claude(false));
    engine.sign_in_with_claude().await.unwrap();
    assert_eq!(engine.agent_sign_in(None, false).await.login, signed_in());
    engine.sign_out_of_claude().await.unwrap();
    assert_eq!(
        engine.agent_sign_in(None, false).await.login,
        Login::SignedOut
    );
}

#[tokio::test]
async fn an_earlier_answer_is_reused_while_claude_is_the_same() {
    let script = fake_claude(true);
    let (engine, _) = engine(Setup {
        claude: Some(script.clone()),
        ..Setup::default()
    });
    let first = engine.agent_sign_in(None, false).await;
    // The program is gone, so only a reused answer can still know its version.
    std::fs::remove_file(&script).unwrap();

    engine.save_api_key("sk-ant-test").unwrap();
    let second = engine.agent_sign_in(Some(&first), false).await;
    assert_eq!(
        second.claude.clone().unwrap().version.as_deref(),
        Some("2.1.289")
    );
    assert_eq!(second.login, first.login);
    assert_eq!(
        second.credential(),
        Credential::ApiKey(ApiKeySource::Keychain)
    );

    let fresh = engine.agent_sign_in(None, false).await;
    assert!(fresh.claude.is_err(), "asked claude again without reusing");
}

#[tokio::test]
async fn another_claude_path_is_not_reused() {
    let (engine, _) = engine(with_claude(true));
    let first = engine.agent_sign_in(None, false).await;
    engine.set_claude_path(Some(&fake_claude(false))).unwrap();
    let second = engine.agent_sign_in(Some(&first), false).await;
    assert_eq!(second.login, Login::SignedOut);
}

#[tokio::test]
async fn a_keychain_that_cant_be_read_is_reported_and_doesnt_stop_the_login() {
    let engine = Engine::with_adapters(
        EngineConfiguration::new(
            folder().join("store"),
            strings(&[("PATH", "/bin:/usr/bin")]),
        ),
        Adapters::none(NoXcode).with_agent_stores(
            FailingApiKeyStore,
            MemoryAgentSecretStore::default(),
            FakeLoginShell::default(),
        ),
    );
    engine.set_claude_path(Some(&fake_claude(true))).unwrap();

    let state = engine.agent_sign_in(None, false).await;
    assert_eq!(
        state.keychain_problem.as_ref().map(|problem| problem.code),
        Some(Code::StorageFailed)
    );
    assert!(!state.has_stored_key);
    assert_eq!(state.credential(), Credential::ClaudeLogin);
    assert_eq!(authentication(&engine).await, Authentication::ClaudeLogin);
}

#[tokio::test]
async fn the_keychain_isnt_read_when_the_environment_has_a_key() {
    let (engine, keys) = engine(Setup {
        environment: &[("ANTHROPIC_API_KEY", "sk-ant-env")],
        key: Some("sk-ant-kc"),
        ..with_claude(true)
    });
    assert_eq!(
        authentication(&engine).await,
        Authentication::ApiKey("sk-ant-env".to_owned())
    );
    assert_eq!(keys.reads(), 0);
}

#[tokio::test]
async fn clearing_the_claude_path_needs_no_claude() {
    let (engine, _) = engine(Setup {
        environment: &[("HOME", "/nonexistent")],
        ..Setup::default()
    });
    engine.set_claude_path(None).unwrap();
}

#[tokio::test]
async fn settings_that_cant_be_read_are_reported() {
    let (engine, _) = engine(Setup::default());
    let file = engine.configuration().settings();
    std::fs::create_dir_all(file.parent().unwrap()).unwrap();
    std::fs::write(&file, "{").unwrap();
    let state = engine.agent_sign_in(None, false).await;
    assert_eq!(state.claude.unwrap_err().code, Code::StorageFailed);
}

// Config directory (ADR-0017)

#[tokio::test]
async fn agents_run_on_the_users_own_login_by_default() {
    let (engine, _) = engine(with_claude(true));
    let state = engine.agent_sign_in(None, false).await;
    assert_eq!(state.config_directory, None);
    assert_eq!(state.config_directory_name(), "~/.claude");
    assert_eq!(
        engine
            .claude_setup()
            .configuration()
            .await
            .unwrap()
            .config_directory,
        None
    );
}

#[tokio::test]
async fn another_config_directory_has_a_login_of_its_own() {
    let (engine, _) = engine(with_claude(true));
    let directory = folder().join("agents");
    engine
        .set_claude_config_directory(Some(&directory))
        .unwrap();
    let state = engine.agent_sign_in(None, false).await;
    assert_eq!(state.config_directory.as_deref(), Some(directory.as_path()));
    assert_eq!(state.login, Login::SignedOut);

    engine.sign_in_with_claude().await.unwrap();
    assert_eq!(engine.agent_sign_in(None, false).await.login, signed_in());
    assert!(
        engine
            .claude_login_command()
            .unwrap()
            .contains("CLAUDE_CONFIG_DIR=")
    );

    engine.set_claude_config_directory(None).unwrap();
    let state = engine.agent_sign_in(None, false).await;
    assert_eq!(
        state.login,
        signed_in(),
        "the user's own login is untouched"
    );
    assert!(
        !engine
            .claude_login_command()
            .unwrap()
            .contains("CLAUDE_CONFIG_DIR")
    );
}

#[tokio::test]
async fn choosing_the_users_own_directory_is_the_default() {
    let (engine, _) = engine(Setup::default());
    let home = directories::BaseDirs::new()
        .unwrap()
        .home_dir()
        .join(".claude");
    engine.set_claude_config_directory(Some(&home)).unwrap();
    assert_eq!(
        engine.agent_sign_in(None, false).await.config_directory,
        None
    );
}

#[tokio::test]
async fn a_config_directory_that_is_a_file_is_refused() {
    let (engine, _) = engine(Setup::default());
    let file = folder().join("file");
    std::fs::write(&file, "").unwrap();
    let error = engine.set_claude_config_directory(Some(&file)).unwrap_err();
    assert_eq!(error.code, Code::InvalidArguments);
}

// Agent variables (ADR-0017)

#[tokio::test]
async fn a_secret_variable_goes_to_the_keychain_and_is_never_shown() {
    let secrets = MemoryAgentSecretStore::default();
    let (engine, _) = engine(Setup {
        secrets: secrets.clone(),
        ..with_claude(true)
    });
    engine
        .set_agent_variable("ANTHROPIC_BASE_URL", "https://gw", false)
        .unwrap();
    engine
        .set_agent_variable("GATEWAY_TOKEN", "tok-123", true)
        .unwrap();

    let state = engine.agent_sign_in(None, false).await;
    assert_eq!(
        state.variables,
        vec![
            variable(
                "ANTHROPIC_BASE_URL",
                Some("https://gw"),
                VariableSource::Crampet
            ),
            variable("GATEWAY_TOKEN", None, VariableSource::Crampet),
        ]
    );
    assert_eq!(
        secrets.stored(),
        HashMap::from([("GATEWAY_TOKEN".to_owned(), "tok-123".to_owned())])
    );
    assert!(!settings_text(&engine).contains("tok-123"));

    let configuration = engine.claude_setup().configuration().await.unwrap();
    assert_eq!(
        configuration
            .variables
            .get("GATEWAY_TOKEN")
            .map(String::as_str),
        Some("tok-123")
    );
    assert_eq!(
        configuration
            .variables
            .get("ANTHROPIC_BASE_URL")
            .map(String::as_str),
        Some("https://gw")
    );

    engine.remove_agent_variable("GATEWAY_TOKEN").unwrap();
    assert!(secrets.stored().is_empty());
    let names: Vec<String> = engine
        .agent_sign_in(None, false)
        .await
        .variables
        .into_iter()
        .map(|variable| variable.name)
        .collect();
    assert_eq!(names, ["ANTHROPIC_BASE_URL"]);
}

#[tokio::test]
async fn a_secret_that_becomes_plain_leaves_the_keychain() {
    let secrets = MemoryAgentSecretStore::default();
    let (engine, _) = engine(Setup {
        secrets: secrets.clone(),
        ..Setup::default()
    });
    engine
        .set_agent_variable("AWS_REGION", "eu-west-1", true)
        .unwrap();
    engine
        .set_agent_variable("AWS_REGION", "eu-west-2", false)
        .unwrap();
    assert!(secrets.stored().is_empty());
    let values: Vec<Option<String>> = engine
        .agent_sign_in(None, false)
        .await
        .variables
        .into_iter()
        .map(|variable| variable.value)
        .collect();
    assert_eq!(values, [Some("eu-west-2".to_owned())]);
}

#[tokio::test]
async fn a_credential_is_a_secret_even_unticked() {
    let secrets = MemoryAgentSecretStore::default();
    let (engine, _) = engine(Setup {
        secrets: secrets.clone(),
        ..Setup::default()
    });
    engine
        .set_agent_variable("ANTHROPIC_API_KEY", "sk-ant-plain", false)
        .unwrap();
    assert_eq!(
        secrets.stored(),
        HashMap::from([("ANTHROPIC_API_KEY".to_owned(), "sk-ant-plain".to_owned())])
    );
    assert!(!settings_text(&engine).contains("sk-ant-plain"));
    let secret: Vec<bool> = engine
        .agent_variables()
        .await
        .unwrap()
        .into_iter()
        .map(|variable| variable.is_secret)
        .collect();
    assert_eq!(secret, [true]);
}

#[tokio::test]
async fn listing_reads_no_secret_and_a_locked_one_stays_listed() {
    let saved = MemoryAgentSecretStore::default();
    let (set_up, _) = engine(Setup {
        secrets: saved.clone(),
        ..Setup::default()
    });
    set_up
        .set_agent_variable("GATEWAY_TOKEN", "tok", true)
        .unwrap();

    let locked = MemoryAgentSecretStore::holding(saved.stored(), true);
    let engine = Engine::with_adapters(
        set_up.configuration().clone(),
        Adapters::none(NoXcode).with_agent_stores(
            MemoryApiKeyStore::new(None),
            locked.clone(),
            FakeLoginShell::default(),
        ),
    );
    let names = |variables: Vec<AgentVariable>| -> Vec<String> {
        variables
            .into_iter()
            .map(|variable| variable.name)
            .collect()
    };
    assert_eq!(
        names(engine.agent_variables().await.unwrap()),
        ["GATEWAY_TOKEN"]
    );
    assert_eq!(
        names(engine.agent_sign_in(None, false).await.variables),
        ["GATEWAY_TOKEN"]
    );
    assert_eq!(locked.reads(), 0);

    let error = engine.claude_setup().configuration().await.unwrap_err();
    assert_eq!(error.code, Code::StorageFailed);
    let start = format!(
        "Can't read GATEWAY_TOKEN from {}",
        crate::KeyStoreName::CURRENT.name
    );
    assert!(error.message.starts_with(&start), "{}", error.message);
}

#[tokio::test]
async fn a_variable_crampet_sets_itself_is_refused() {
    for name in ["CLAUDE_CONFIG_DIR", "HOME", "PATH"] {
        let (engine, _) = engine(Setup::default());
        let error = engine
            .set_agent_variable(name, "/tmp/x", false)
            .unwrap_err();
        assert_eq!(error.code, Code::InvalidArguments, "{name}");
    }
}

#[tokio::test]
async fn a_name_that_isnt_a_variables_is_refused() {
    for name in ["", "1ABC", "MY-VAR", "A B"] {
        let (engine, _) = engine(Setup::default());
        let error = engine.set_agent_variable(name, "x", false).unwrap_err();
        assert_eq!(error.code, Code::InvalidArguments, "{name}");
    }
}

#[tokio::test]
async fn bedrock_variables_come_first() {
    let (engine, _) = engine(Setup {
        key: Some("sk-ant-kc"),
        ..with_claude(true)
    });
    engine
        .set_agent_variable("CLAUDE_CODE_USE_BEDROCK", "1", false)
        .unwrap();
    engine
        .set_agent_variable("AWS_REGION", "eu-west-1", false)
        .unwrap();
    let state = engine.agent_sign_in(None, false).await;
    assert_eq!(
        state.credential(),
        Credential::CloudProvider("Amazon Bedrock".to_owned())
    );
    assert!(state.api_key.is_none() && state.has_stored_key);
    assert_eq!(
        authentication(&engine).await,
        Authentication::CloudProvider(strings(&[
            ("CLAUDE_CODE_USE_BEDROCK", "1"),
            ("AWS_REGION", "eu-west-1"),
        ]))
    );
}

#[tokio::test]
async fn the_login_shells_key_is_used_and_only_its_agent_variables() {
    let (engine, _) = engine(Setup {
        shell: FakeLoginShell::exporting(&[("ANTHROPIC_API_KEY", "sk-ant-shell")]),
        ..with_claude(true)
    });
    let state = engine.agent_sign_in(None, false).await;
    assert_eq!(
        state.credential(),
        Credential::ApiKey(ApiKeySource::Environment)
    );
    assert_eq!(
        state.variables,
        vec![variable(
            "ANTHROPIC_API_KEY",
            None,
            VariableSource::LoginShell
        )]
    );
    assert_eq!(
        authentication(&engine).await,
        Authentication::ApiKey("sk-ant-shell".to_owned())
    );
}

#[tokio::test]
async fn the_process_wins_over_crampet_which_wins_over_the_shell() {
    let (engine, _) = engine(Setup {
        environment: &[("AWS_PROFILE", "process"), ("UNRELATED_TOKEN", "x")],
        shell: FakeLoginShell::exporting(&[("AWS_REGION", "us-east-1"), ("AWS_PROFILE", "shell")]),
        ..Setup::default()
    });
    engine
        .set_agent_variable("AWS_REGION", "eu-west-1", false)
        .unwrap();
    engine
        .set_agent_variable("AWS_PROFILE", "crampet", false)
        .unwrap();
    assert_eq!(
        engine.agent_sign_in(None, false).await.variables,
        vec![
            variable("AWS_REGION", Some("eu-west-1"), VariableSource::Crampet),
            variable("AWS_PROFILE", Some("process"), VariableSource::Process),
        ]
    );
}

#[tokio::test]
async fn checking_again_reads_the_shell_again() {
    let shell = FakeLoginShell::default();
    let (engine, _) = engine(Setup {
        shell: shell.clone(),
        ..Setup::default()
    });
    engine.agent_sign_in(None, false).await;
    assert_eq!(shell.refreshes(), 0);
    shell.export(&[("ANTHROPIC_API_KEY", "sk-new")]);
    assert_eq!(
        engine.agent_sign_in(None, true).await.credential(),
        Credential::ApiKey(ApiKeySource::Environment)
    );
    assert_eq!(shell.refreshes(), 1);
}
