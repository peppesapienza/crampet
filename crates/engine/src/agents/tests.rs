//! How agents authenticate, through the use cases Settings calls, with a fake `claude` script, a
//! Keychain in memory and a fake login shell. Unit tests: they read `ClaudeSetup::configuration`.
//! Unix only: the fake is a shell script.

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

use crate::sign_in::{
    Account, AgentSignIn, AgentVariable, ApiKeySource, Credential, Login, VariableSource,
};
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

async fn sign_in(engine: &Engine) -> AgentSignIn {
    engine.agent_sign_in(None, false).await
}

async fn variable_names(engine: &Engine) -> Vec<String> {
    let variables = sign_in(engine).await.variables;
    variables.into_iter().map(|v| v.name).collect()
}

#[tokio::test]
async fn a_login_alone_is_what_agents_use() {
    // Given a signed-in `claude` and no key
    let (engine, _) = engine(with_claude(true));

    // When the sign-in state is read
    let state = sign_in(&engine).await;

    // Then the login is the only credential
    assert_eq!(state.login, signed_in());
    assert!(state.api_key.is_none() && !state.has_stored_key);
    assert_eq!(state.credential(), Credential::ClaudeLogin);
    let claude = state.claude.clone().unwrap();
    assert_eq!(claude.version.as_deref(), Some("2.1.289"));
    assert_eq!(state.claude_path, Some(claude.executable));
}

#[tokio::test]
async fn a_saved_key_comes_before_the_login_until_it_is_removed() {
    // Given a signed-in `claude`
    let (engine, keys) = engine(with_claude(true));

    // When a key is saved, padded
    engine.save_api_key("  sk-ant-test\n").unwrap();

    // Then it is stored trimmed and used, the login kept to go back to
    assert_eq!(keys.stored().as_deref(), Some("sk-ant-test"));
    let state = sign_in(&engine).await;
    assert_eq!(
        state.credential(),
        Credential::ApiKey(ApiKeySource::Keychain)
    );
    assert!(state.has_stored_key);
    assert_eq!(state.login, signed_in());
    engine.remove_api_key().unwrap();
    let state = sign_in(&engine).await;
    assert_eq!(state.credential(), Credential::ClaudeLogin);
    assert!(!state.has_stored_key);
}

#[tokio::test]
async fn without_a_login_the_environments_key_wins_or_there_is_no_credential() {
    let environments_key: &[(&str, &str)] = &[("ANTHROPIC_API_KEY", "sk-ant-env")];
    // Given a signed-out `claude`
    for (name, environment, key, credential) in [
        (
            "the environment's key comes before the Keychain's",
            environments_key,
            Some("sk-ant-kc"),
            Credential::ApiKey(ApiKeySource::Environment),
        ),
        ("neither", &[], None, Credential::Missing),
    ] {
        let (engine, _) = engine(Setup {
            environment,
            key,
            ..with_claude(false)
        });

        // When the sign-in state is read
        let state = sign_in(&engine).await;

        // Then the credential is the row's, still signed out
        assert_eq!(state.credential(), credential, "{name}");
        assert_eq!(state.has_stored_key, key.is_some(), "{name}");
        assert_eq!(state.login, Login::SignedOut, "{name}");
    }
}

#[tokio::test]
async fn an_empty_key_is_refused() {
    // An engine with no stored key
    let (engine, keys) = engine(Setup::default());

    // When a blank key is saved
    let error = engine.save_api_key(" \n").unwrap_err();

    // Then it is refused and nothing is stored
    assert_eq!(error.code, Code::InvalidArguments);
    assert_eq!(keys.stored(), None);
}

#[tokio::test]
async fn a_claude_path_is_kept_until_cleared() {
    // An engine and a `claude` to point it at
    let (engine, _) = engine(Setup::default());
    let script = fake_claude(true);

    // When it is set
    engine.set_claude_path(Some(&script)).unwrap();

    // Then it is kept, and clearing it needs no `claude`
    assert_eq!(sign_in(&engine).await.claude_path, Some(script));
    engine.set_claude_path(None).unwrap();
    assert_eq!(sign_in(&engine).await.claude_path, None);
}

#[tokio::test]
async fn a_claude_path_that_isnt_a_program_is_refused() {
    // An engine with no `claude` chosen
    let (engine, _) = engine(Setup::default());

    // When a path with no program is chosen
    let error = engine
        .set_claude_path(Some(Path::new("/nowhere/claude")))
        .unwrap_err();

    // Then it is refused by name
    assert_eq!(error.code, Code::AgentBackendUnavailable);
    assert_eq!(error.message, "/nowhere/claude isn't a program");
}

#[tokio::test]
async fn a_claude_path_that_went_away_is_reported() {
    // Given a chosen `claude`, then removed
    let script = fake_claude(true);
    let (engine, _) = engine(Setup {
        claude: Some(script.clone()),
        ..Setup::default()
    });
    std::fs::remove_file(&script).unwrap();

    // When the sign-in state is read
    let state = sign_in(&engine).await;

    // Then the path is still there for Settings to show and clear
    let error = state.claude.clone().unwrap_err();
    assert_eq!(error.code, Code::AgentBackendUnavailable);
    assert_eq!(state.login, Login::Unknown);
    assert_eq!(state.claude_path, Some(script));
}

#[tokio::test]
async fn signing_in_and_out_changes_the_login() {
    // Given a signed-out `claude`
    let (engine, _) = engine(with_claude(false));

    // When signing in, then out, each changes the login
    engine.sign_in_with_claude().await.unwrap();
    assert_eq!(sign_in(&engine).await.login, signed_in());
    engine.sign_out_of_claude().await.unwrap();
    assert_eq!(sign_in(&engine).await.login, Login::SignedOut);
}

#[tokio::test]
async fn an_earlier_answer_is_reused_while_claude_is_the_same() {
    // Given an answer, after which the program is gone: only a reused one knows its version
    let script = fake_claude(true);
    let (engine, _) = engine(Setup {
        claude: Some(script.clone()),
        ..Setup::default()
    });
    let first = sign_in(&engine).await;
    std::fs::remove_file(&script).unwrap();
    engine.save_api_key("sk-ant-test").unwrap();

    // When asked again with and without it
    let second = engine.agent_sign_in(Some(&first), false).await;
    let fresh = sign_in(&engine).await;

    // Then `claude`'s answer is reused, but the key is read anew
    assert_eq!(
        second.claude.clone().unwrap().version.as_deref(),
        Some("2.1.289")
    );
    assert_eq!(second.login, first.login);
    assert_eq!(
        second.credential(),
        Credential::ApiKey(ApiKeySource::Keychain)
    );
    assert!(fresh.claude.is_err());
}

#[tokio::test]
async fn another_claude_path_is_not_reused() {
    // Given an answer from one `claude`, then another chosen
    let (engine, _) = engine(with_claude(true));
    let first = sign_in(&engine).await;
    engine.set_claude_path(Some(&fake_claude(false))).unwrap();

    // When asked again with the first answer
    let second = engine.agent_sign_in(Some(&first), false).await;

    // Then the new program's login is reported
    assert_eq!(second.login, Login::SignedOut);
}

#[tokio::test]
async fn a_keychain_that_cant_be_read_is_reported_and_doesnt_stop_the_login() {
    // Given a locked Keychain and a signed-in `claude`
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

    // When the sign-in state is read
    let state = sign_in(&engine).await;

    // Then the Keychain problem is reported and the login used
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
    // Given a key in both
    let (engine, keys) = engine(Setup {
        environment: &[("ANTHROPIC_API_KEY", "sk-ant-env")],
        key: Some("sk-ant-kc"),
        ..with_claude(true)
    });

    // When an agent's authentication is chosen
    let used = authentication(&engine).await;

    // Then the environment's key is used, the Keychain unread
    assert_eq!(used, Authentication::ApiKey("sk-ant-env".to_owned()));
    assert_eq!(keys.reads(), 0);
}

#[tokio::test]
async fn settings_that_cant_be_read_are_reported() {
    // Given a settings file that isn't JSON
    let (engine, _) = engine(Setup::default());
    let file = engine.configuration().settings();
    std::fs::create_dir_all(file.parent().unwrap()).unwrap();
    std::fs::write(&file, "{").unwrap();

    // When the sign-in state is read
    let state = sign_in(&engine).await;

    // Then it reports a storage failure
    assert_eq!(state.claude.unwrap_err().code, Code::StorageFailed);
}

// Config directory (ADR-0017)

#[tokio::test]
async fn agents_run_on_the_users_own_login_by_default_or_when_it_is_chosen() {
    let home = directories::BaseDirs::new()
        .unwrap()
        .home_dir()
        .join(".claude");
    // Given no choice, or the user's own directory chosen
    for (name, chosen) in [("default", None), ("~/.claude chosen", Some(&home))] {
        let (engine, _) = engine(with_claude(true));
        if let Some(chosen) = chosen {
            engine.set_claude_config_directory(Some(chosen)).unwrap();
        }

        // When the state and an agent's configuration are read
        let state = sign_in(&engine).await;
        let configuration = engine.claude_setup().configuration().await.unwrap();

        // Then no config directory is set
        assert_eq!(state.config_directory, None, "{name}");
        assert_eq!(state.config_directory_name(), "~/.claude", "{name}");
        assert_eq!(configuration.config_directory, None, "{name}");
    }
}

#[tokio::test]
async fn another_config_directory_has_a_login_of_its_own() {
    // Given a user signed in to `claude`
    let (engine, _) = engine(with_claude(true));
    let directory = folder().join("agents");

    // When another directory is chosen
    engine
        .set_claude_config_directory(Some(&directory))
        .unwrap();

    // Then it is signed out until signed in there
    let state = sign_in(&engine).await;
    assert_eq!(state.config_directory.as_deref(), Some(directory.as_path()));
    assert_eq!(state.login, Login::SignedOut);
    engine.sign_in_with_claude().await.unwrap();
    assert_eq!(sign_in(&engine).await.login, signed_in());
    let command = engine.claude_login_command().unwrap();
    assert!(command.contains("CLAUDE_CONFIG_DIR="), "{command}");

    // Then going back leaves the user's own login untouched
    engine.set_claude_config_directory(None).unwrap();
    assert_eq!(sign_in(&engine).await.login, signed_in());
    let command = engine.claude_login_command().unwrap();
    assert!(!command.contains("CLAUDE_CONFIG_DIR"), "{command}");
}

#[tokio::test]
async fn a_config_directory_that_is_a_file_is_refused() {
    // A file where a directory should be
    let (engine, _) = engine(Setup::default());
    let file = folder().join("file");
    std::fs::write(&file, "").unwrap();

    // When it is chosen as the config directory
    let error = engine.set_claude_config_directory(Some(&file)).unwrap_err();

    // Then it is refused
    assert_eq!(error.code, Code::InvalidArguments);
}

// Agent variables (ADR-0017)

#[tokio::test]
async fn a_secret_variable_goes_to_the_keychain_and_is_never_shown() {
    // A signed-in engine with an empty Keychain
    let secrets = MemoryAgentSecretStore::default();
    let (engine, _) = engine(Setup {
        secrets: secrets.clone(),
        ..with_claude(true)
    });

    // When a plain and a secret variable are set
    engine
        .set_agent_variable("ANTHROPIC_BASE_URL", "https://gw", false)
        .unwrap();
    engine
        .set_agent_variable("GATEWAY_TOKEN", "tok-123", true)
        .unwrap();

    // Then the secret is listed without its value, kept out of the settings, and given to agents
    assert_eq!(
        sign_in(&engine).await.variables,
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
    let given = engine.claude_setup().configuration().await.unwrap();
    assert_eq!(given.variables["GATEWAY_TOKEN"], "tok-123");
    assert_eq!(given.variables["ANTHROPIC_BASE_URL"], "https://gw");
    engine.remove_agent_variable("GATEWAY_TOKEN").unwrap();
    assert!(secrets.stored().is_empty());
    assert_eq!(variable_names(&engine).await, ["ANTHROPIC_BASE_URL"]);
}

#[tokio::test]
async fn a_secret_that_becomes_plain_leaves_the_keychain() {
    // Given a secret variable
    let secrets = MemoryAgentSecretStore::default();
    let (engine, _) = engine(Setup {
        secrets: secrets.clone(),
        ..Setup::default()
    });
    engine
        .set_agent_variable("AWS_REGION", "eu-west-1", true)
        .unwrap();

    // When it is set again, plain
    engine
        .set_agent_variable("AWS_REGION", "eu-west-2", false)
        .unwrap();

    // Then only the settings hold it
    assert!(secrets.stored().is_empty());
    assert_eq!(
        sign_in(&engine).await.variables,
        vec![variable(
            "AWS_REGION",
            Some("eu-west-2"),
            VariableSource::Crampet
        )]
    );
}

#[tokio::test]
async fn a_credential_is_a_secret_even_unticked() {
    // An engine with an empty Keychain
    let secrets = MemoryAgentSecretStore::default();
    let (engine, _) = engine(Setup {
        secrets: secrets.clone(),
        ..Setup::default()
    });

    // When an API key is set as plain
    engine
        .set_agent_variable("ANTHROPIC_API_KEY", "sk-ant-plain", false)
        .unwrap();

    // Then it is stored as a secret
    assert_eq!(
        secrets.stored(),
        HashMap::from([("ANTHROPIC_API_KEY".to_owned(), "sk-ant-plain".to_owned())])
    );
    assert!(!settings_text(&engine).contains("sk-ant-plain"));
    let variables = engine.agent_variables().await.unwrap();
    assert!(variables.iter().all(|v| v.is_secret) && variables.len() == 1);
}

#[tokio::test]
async fn listing_reads_no_secret_and_a_locked_one_stays_listed() {
    // Given a secret saved, and its Keychain locked since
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

    // When it is listed
    let listed = engine.agent_variables().await.unwrap();

    // Then nothing was read, and only an agent's start fails
    assert_eq!(listed.len(), 1);
    assert_eq!(variable_names(&engine).await, ["GATEWAY_TOKEN"]);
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
async fn a_name_crampet_sets_itself_or_that_isnt_a_variables_is_refused() {
    // Each name that can't be set
    let (engine, _) = engine(Setup::default());
    for name in [
        "CLAUDE_CONFIG_DIR",
        "HOME",
        "PATH",
        "",
        "1ABC",
        "MY-VAR",
        "A B",
    ] {
        // When it is set
        let error = engine.set_agent_variable(name, "x", false).unwrap_err();

        // Then it is refused
        assert_eq!(error.code, Code::InvalidArguments, "{name}");
    }
}

#[tokio::test]
async fn bedrock_variables_come_first() {
    // Given a login and a stored key
    let (engine, _) = engine(Setup {
        key: Some("sk-ant-kc"),
        ..with_claude(true)
    });

    // When Bedrock is set up
    engine
        .set_agent_variable("CLAUDE_CODE_USE_BEDROCK", "1", false)
        .unwrap();
    engine
        .set_agent_variable("AWS_REGION", "eu-west-1", false)
        .unwrap();

    // Then Bedrock is used before the login and the key
    let state = sign_in(&engine).await;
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
async fn the_login_shells_key_is_used() {
    // Given a key only the login shell exports
    let (engine, _) = engine(Setup {
        shell: FakeLoginShell::exporting(&[("ANTHROPIC_API_KEY", "sk-ant-shell")]),
        ..with_claude(true)
    });

    // When the sign-in state is read
    let state = sign_in(&engine).await;

    // Then the shell's key is used, its value hidden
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
    // Given variables from all three, and one that isn't an agent's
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

    // When the variables are listed
    let variables = sign_in(&engine).await.variables;

    // Then each comes from the strongest source
    assert_eq!(
        variables,
        vec![
            variable("AWS_REGION", Some("eu-west-1"), VariableSource::Crampet),
            variable("AWS_PROFILE", Some("process"), VariableSource::Process),
        ]
    );
}

#[tokio::test]
async fn checking_again_reads_the_shell_again() {
    // Given a shell read once, then given a key
    let shell = FakeLoginShell::default();
    let (engine, _) = engine(Setup {
        shell: shell.clone(),
        ..Setup::default()
    });
    sign_in(&engine).await;
    assert_eq!(shell.refreshes(), 0);
    shell.export(&[("ANTHROPIC_API_KEY", "sk-new")]);

    // When asked to check again
    let state = engine.agent_sign_in(None, true).await;

    // Then the new key is found
    assert_eq!(
        state.credential(),
        Credential::ApiKey(ApiKeySource::Environment)
    );
    assert_eq!(shell.refreshes(), 1);
}
