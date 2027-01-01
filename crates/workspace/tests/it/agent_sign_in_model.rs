//! The Claude Code page of the Agents screen on an access that
//! keeps a login and a key in memory.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use async_trait::async_trait;
use crampet_engine::sign_in::AgentSignIn;
use crampet_engine::sign_in::{
    Account, AgentVariable, ApiKeySource, ClaudeExecutable, Credential, Login, VariableSource,
};
use crampet_primitives::CrampetError;
use crampet_primitives::error::Code;
use crampet_workspace::settings::{AgentAccess, AgentSignInModel, TestOutcome};
use tokio::sync::Notify;

#[derive(Debug, Default)]
struct State {
    signed_in: bool,
    key: Option<String>,
    saved: Vec<String>,
    save_failure: Option<CrampetError>,
    sign_in_failure: Option<CrampetError>,
    sign_in_waits: bool,
    test_failure: Option<CrampetError>,
    /// What each `agent_sign_in` was given: whether an earlier answer…
    reused: Vec<bool>,
    /// …and whether to read the login shell again.
    refreshed_shell: Vec<bool>,
    directory: Option<PathBuf>,
    variables: BTreeMap<String, String>,
}

/// An `AgentAccess` with a login and a key in memory.
#[derive(Debug, Default)]
struct FakeAgentAccess {
    state: Mutex<State>,
    /// Told when a sign-in starts waiting.
    waiting: Notify,
}

impl FakeAgentAccess {
    fn new(signed_in: bool, key: Option<&str>) -> Arc<Self> {
        Arc::new(Self {
            state: Mutex::new(State {
                signed_in,
                key: key.map(str::to_owned),
                ..State::default()
            }),
            waiting: Notify::new(),
        })
    }

    fn signed_in() -> Arc<Self> {
        Self::new(true, None)
    }

    fn signed_out() -> Arc<Self> {
        Self::new(false, None)
    }

    fn with<T>(&self, read: impl FnOnce(&mut State) -> T) -> T {
        read(&mut self.state.lock().unwrap())
    }
}

#[async_trait]
impl AgentAccess for FakeAgentAccess {
    async fn agent_sign_in(
        &self,
        previous: Option<&AgentSignIn>,
        refreshing_shell: bool,
    ) -> AgentSignIn {
        self.with(|state| {
            state.reused.push(previous.is_some());
            state.refreshed_shell.push(refreshing_shell);
            AgentSignIn {
                claude_path: None,
                claude: Ok(ClaudeExecutable {
                    executable: PathBuf::from("/usr/local/bin/claude"),
                    version: Some("2.1.289".to_owned()),
                }),
                config_directory: state.directory.clone(),
                has_stored_key: state.key.is_some(),
                api_key: state.key.as_ref().map(|_| ApiKeySource::Keychain),
                cloud_provider: None,
                signing_variable: None,
                login: if state.signed_in {
                    Login::SignedIn(Account {
                        email: None,
                        plan: None,
                    })
                } else {
                    Login::SignedOut
                },
                variables: state
                    .variables
                    .iter()
                    .map(|(name, value)| AgentVariable {
                        name: name.clone(),
                        value: Some(value.clone()),
                        is_secret: false,
                        source: VariableSource::Crampet,
                    })
                    .collect(),
                keychain_problem: None,
            }
        })
    }

    async fn save_api_key(&self, key: &str) -> Result<(), CrampetError> {
        self.with(|state| {
            if let Some(failure) = &state.save_failure {
                return Err(failure.clone());
            }
            state.saved.push(key.to_owned());
            state.key = Some(key.to_owned());
            Ok(())
        })
    }

    async fn remove_api_key(&self) -> Result<(), CrampetError> {
        self.with(|state| state.key = None);
        Ok(())
    }

    async fn set_claude_path(&self, _path: Option<&Path>) -> Result<(), CrampetError> {
        Ok(())
    }

    async fn set_claude_config_directory(
        &self,
        directory: Option<&Path>,
    ) -> Result<(), CrampetError> {
        self.with(|state| state.directory = directory.map(Path::to_path_buf));
        Ok(())
    }

    fn isolated_claude_config_directory(&self) -> Option<PathBuf> {
        Some(PathBuf::from("/tmp/agents"))
    }

    async fn set_agent_variable(
        &self,
        name: &str,
        value: &str,
        _is_secret: bool,
    ) -> Result<(), CrampetError> {
        self.with(|state| state.variables.insert(name.to_owned(), value.to_owned()));
        Ok(())
    }

    async fn remove_agent_variable(&self, name: &str) -> Result<(), CrampetError> {
        self.with(|state| state.variables.remove(name));
        Ok(())
    }

    async fn claude_login_command(&self) -> Result<String, CrampetError> {
        Ok(self.with(|state| {
            let prefix = state
                .directory
                .as_ref()
                .map_or_default(|d| format!("CLAUDE_CONFIG_DIR={} ", d.display()));
            format!("{prefix}claude auth login")
        }))
    }

    async fn sign_in_with_claude(&self) -> Result<(), CrampetError> {
        let (failure, waits) =
            self.with(|state| (state.sign_in_failure.clone(), state.sign_in_waits));
        if let Some(failure) = failure {
            return Err(failure);
        }
        if waits {
            self.waiting.notify_one();
            std::future::pending::<()>().await;
        }
        self.with(|state| state.signed_in = true);
        Ok(())
    }

    async fn sign_out_of_claude(&self) -> Result<(), CrampetError> {
        self.with(|state| state.signed_in = false);
        Ok(())
    }

    async fn test_agent_sign_in(&self) -> Result<(), CrampetError> {
        self.with(|state| state.test_failure.clone())
            .map_or(Ok(()), Err)
    }
}

fn credential(model: &AgentSignInModel) -> Option<Credential> {
    model.state().map(AgentSignIn::credential)
}

#[tokio::test]
async fn refresh_shows_what_agents_would_use() {
    // Given a signed-in access not yet read
    let mut model = AgentSignInModel::new(FakeAgentAccess::signed_in());
    assert!(model.state().is_none() && !model.can_test());

    // When it's refreshed
    model.refresh(false, false).await;

    // Then agents would use the Claude login, which can be tested
    assert_eq!(credential(&model), Some(Credential::ClaudeLogin));
    assert!(model.can_test());
}

#[tokio::test]
async fn saving_a_key_clears_the_draft_and_reads_the_settings_again() {
    // Given a key typed in the draft
    let access = FakeAgentAccess::signed_in();
    let mut model = AgentSignInModel::new(access.clone());
    model.api_key_draft = "sk-ant-test".to_owned();
    assert!(model.can_save_api_key());

    // When it's saved
    model.save_api_key().await;

    // Then the draft clears and the key is what agents use
    assert_eq!(access.with(|s| s.saved.clone()), ["sk-ant-test"]);
    assert!(model.api_key_draft.is_empty() && !model.can_save_api_key());
    assert_eq!(
        credential(&model),
        Some(Credential::ApiKey(ApiKeySource::Keychain))
    );
    assert_eq!(model.state().map(|s| s.has_stored_key), Some(true));
}

#[tokio::test]
async fn a_key_that_cant_be_saved_is_kept_in_the_draft_and_reported() {
    // Given a keychain that refuses
    let access = FakeAgentAccess::signed_in();
    access.with(|s| {
        s.save_failure = Some(CrampetError::new(Code::StorageFailed, "Keychain is locked"));
    });
    let mut model = AgentSignInModel::new(access);
    model.api_key_draft = "sk-ant-test".to_owned();

    // When the key is saved
    model.save_api_key().await;

    // Then the failure shows and the draft stays
    assert_eq!(
        model.failure.as_ref().map(|f| f.message.as_str()),
        Some("Keychain is locked")
    );
    assert_eq!(model.api_key_draft, "sk-ant-test");
    assert_eq!(model.state().map(|s| s.has_stored_key), Some(false));
}

#[tokio::test]
async fn removing_the_key_goes_back_to_the_login() {
    // Given a signed-in access with a stored key
    let mut model = AgentSignInModel::new(FakeAgentAccess::new(true, Some("sk-ant-test")));
    model.refresh(false, false).await;
    assert_eq!(
        credential(&model),
        Some(Credential::ApiKey(ApiKeySource::Keychain))
    );

    // When the key is removed
    model.remove_api_key().await;

    // Then agents use the login again
    assert_eq!(credential(&model), Some(Credential::ClaudeLogin));
}

#[tokio::test]
async fn signing_in_shows_the_new_login() {
    // Given a signed-out access
    let mut model = AgentSignInModel::new(FakeAgentAccess::signed_out());
    model.refresh(false, false).await;
    assert_eq!(credential(&model), Some(Credential::Missing));

    // When the user signs in
    model.sign_in_with_claude().await;

    // Then the login shows
    assert_eq!(credential(&model), Some(Credential::ClaudeLogin));
    assert!(!model.is_signing_in());
    assert!(model.failure.is_none());
}

#[tokio::test]
async fn only_a_sign_in_or_out_asks_claude_again() {
    // Given a model already read
    let access = FakeAgentAccess::signed_in();
    let mut model = AgentSignInModel::new(access.clone());
    model.refresh(false, false).await;
    model.api_key_draft = "sk-ant-test".to_owned();

    // When the key and the path change, then it signs out and in
    model.save_api_key().await;
    model.remove_api_key().await;
    model.set_claude_path(None).await;
    model.sign_out_of_claude().await;
    model.sign_in_with_claude().await;

    // Then only the last two ignore the earlier answer
    assert_eq!(
        access.with(|s| s.reused.clone()),
        [false, true, true, true, false, false]
    );
}

#[test]
fn secret_drafts_are_never_printed_and_are_forgotten_on_discard() {
    // Given a key and a secret variable typed
    let mut model = AgentSignInModel::new(FakeAgentAccess::signed_out());
    model.api_key_draft = "sk-ant-secret".to_owned();
    model.prepare_variable("GATEWAY_TOKEN", "tok-secret", true);

    // When the model is printed
    let printed = format!("{model:?} {model:#?}");

    // Then neither secret shows
    assert!(!printed.contains("sk-ant") && !printed.contains("tok-secret"));

    // When the draft is discarded
    model.discard_draft();

    // Then both are forgotten
    assert!(model.api_key_draft.is_empty() && model.variable_value.is_empty());
}

#[tokio::test]
async fn a_variable_is_added_to_the_settings_and_removed_again() {
    // Given a filled variable form
    let access = FakeAgentAccess::signed_in();
    let mut model = AgentSignInModel::new(access.clone());
    assert!(!model.can_add_variable());
    model.prepare_variable("CLAUDE_CODE_USE_BEDROCK", "1", false);
    assert!(model.can_add_variable());

    // When it's added
    model.add_variable().await;

    // Then it's saved, listed, and the form clears
    assert_eq!(
        access.with(|s| s.variables.clone()),
        BTreeMap::from([("CLAUDE_CODE_USE_BEDROCK".to_owned(), "1".to_owned())])
    );
    assert!(
        model.variable_name.is_empty()
            && model.variable_value.is_empty()
            && !model.variable_is_secret
    );
    let names: Vec<&str> = model
        .state()
        .map_or_default(|s| s.variables.iter().map(|v| v.name.as_str()).collect());
    assert_eq!(names, ["CLAUDE_CODE_USE_BEDROCK"]);

    // When it's removed
    model.remove_variable("CLAUDE_CODE_USE_BEDROCK").await;

    // Then it's gone
    assert!(access.with(|s| s.variables.is_empty()));
}

#[tokio::test]
async fn choosing_a_directory_reads_its_login_and_command() {
    // Given a model reading the default directory
    let access = FakeAgentAccess::signed_in();
    let mut model = AgentSignInModel::new(access.clone());
    model.refresh(false, false).await;
    assert_eq!(model.login_command(), Some("claude auth login"));

    // When the isolated directory is chosen
    let isolated = model.isolated_config_directory();
    model.set_config_directory(isolated.as_deref()).await;

    // Then the login command names it and the login is asked afresh
    assert_eq!(
        model.state().and_then(|s| s.config_directory.clone()),
        isolated
    );
    assert_eq!(
        model.login_command(),
        Some("CLAUDE_CONFIG_DIR=/tmp/agents claude auth login")
    );
    assert_eq!(
        access.with(|s| s.reused.last().copied()),
        Some(false),
        "another directory has another login"
    );
}

#[tokio::test]
async fn checking_again_reads_the_login_shell_again() {
    // Given a model already read
    let access = FakeAgentAccess::signed_in();
    let mut model = AgentSignInModel::new(access.clone());
    model.refresh(false, false).await;

    // When the user checks again
    model.check_again().await;

    // Then only then is the login shell re-read
    assert_eq!(access.with(|s| s.refreshed_shell.clone()), [false, true]);
}

#[tokio::test]
async fn a_sign_in_that_fails_is_reported() {
    // Given a sign-in that times out
    let access = FakeAgentAccess::signed_out();
    access.with(|s| s.sign_in_failure = Some(CrampetError::new(Code::Timeout, "Not finished")));
    let mut model = AgentSignInModel::new(access);

    // When the user signs in
    model.sign_in_with_claude().await;

    // Then the failure shows beside where things stand
    assert_eq!(model.failure.as_ref().map(|f| f.code), Some(Code::Timeout));
    assert!(
        model.state().is_some(),
        "read again, so it shows where things stand"
    );
    assert!(!model.is_signing_in());
}

#[tokio::test]
async fn cancelling_a_sign_in_ends_it_without_a_failure() {
    // Given a sign-in that never finishes
    let access = FakeAgentAccess::signed_out();
    access.with(|s| s.sign_in_waits = true);
    let mut model = AgentSignInModel::new(access.clone());
    let cancel = model.sign_in_cancel();

    // When it's cancelled while waiting
    // The sign-in borrows the model, so the fake says when it waits.
    tokio::join!(model.sign_in_with_claude(), async {
        access.waiting.notified().await;
        cancel.cancel();
    });

    // Then it ends signed out, with no failure
    assert!(!model.is_signing_in());
    assert!(model.failure.is_none());
    assert_eq!(
        access.with(|s| s.reused.clone()),
        [false],
        "read again, outside the cancelled sign-in"
    );
    assert_eq!(
        model.state().map(|s| s.login.clone()),
        Some(Login::SignedOut)
    );
}

#[tokio::test]
async fn a_test_request_passes_or_says_what_to_do_until_a_setting_changes() {
    // Given a signed-in model
    let access = FakeAgentAccess::signed_in();
    let mut model = AgentSignInModel::new(access.clone());
    model.refresh(false, false).await;

    // When it's tested
    model.test().await;

    // Then it passes
    assert_eq!(model.test_outcome(), Some(&TestOutcome::Passed));

    // Given a backend that now fails
    let failure = CrampetError::new(Code::AgentBackendUnavailable, "Claude Code couldn't answer")
        .with_hint("Sign in again");
    access.with(|s| s.test_failure = Some(failure.clone()));

    // When it's tested again
    model.test().await;

    // Then the failure and its hint show
    assert_eq!(model.test_outcome(), Some(&TestOutcome::Failed(failure)));
    assert!(!model.is_testing());

    // When a setting changes
    model.remove_api_key().await;

    // Then the result is voided
    assert_eq!(
        model.test_outcome(),
        None,
        "a changed setting voids the result"
    );
}
