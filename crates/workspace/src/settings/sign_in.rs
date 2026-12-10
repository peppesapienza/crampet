//! `AgentSignInModel.swift`.

use std::fmt;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use crampet_engine::AgentSignIn;
use crampet_engine::sign_in::{AgentVariable, Credential};
use crampet_primitives::CrampetError;
use tokio::sync::Notify;

use super::AgentAccess;

/// How a test request ended.
#[derive(Debug, Clone, PartialEq)]
pub enum TestOutcome {
    Passed,
    Failed(CrampetError),
}

/// Stops waiting for a browser sign-in, from outside the model while `sign_in_with_claude` runs:
/// Swift cancels the sign-in's own `Task`.
#[derive(Debug, Clone, Default)]
pub struct SignInCancel(Arc<Notify>);

impl SignInCancel {
    pub fn cancel(&self) {
        self.0.notify_waiters();
    }
}

/// The Claude Code page of the Agents screen: what agents would authenticate with, and the
/// actions that change it (ADR-0017). The key and a variable's value are typed into drafts and go
/// to the keychain or the settings through `Engine`; neither is kept here once saved.
pub struct AgentSignInModel {
    /// `None` until the first `refresh`.
    state: Option<AgentSignIn>,
    /// `claude auth login` for the chosen directory, to copy into a terminal.
    login_command: Option<String>,
    pub api_key_draft: String,
    pub variable_name: String,
    pub variable_value: String,
    pub variable_is_secret: bool,
    is_signing_in: bool,
    is_testing: bool,
    test_outcome: Option<TestOutcome>,
    /// Shown to the user, who dismisses it by setting it to `None`.
    pub failure: Option<CrampetError>,
    access: Arc<dyn AgentAccess>,
    sign_in: SignInCancel,
}

// The drafts are secrets (AGENTS.md): printing the model shows neither them nor the state.
impl fmt::Debug for AgentSignInModel {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("AgentSignInModel")
    }
}

impl AgentSignInModel {
    pub fn new(access: Arc<dyn AgentAccess>) -> Self {
        Self {
            state: None,
            login_command: None,
            api_key_draft: String::new(),
            variable_name: String::new(),
            variable_value: String::new(),
            variable_is_secret: false,
            is_signing_in: false,
            is_testing: false,
            test_outcome: None,
            failure: None,
            access,
            sign_in: SignInCancel::default(),
        }
    }

    pub fn state(&self) -> Option<&AgentSignIn> {
        self.state.as_ref()
    }

    pub fn login_command(&self) -> Option<&str> {
        self.login_command.as_deref()
    }

    pub fn is_signing_in(&self) -> bool {
        self.is_signing_in
    }

    pub fn is_testing(&self) -> bool {
        self.is_testing
    }

    pub fn test_outcome(&self) -> Option<&TestOutcome> {
        self.test_outcome.as_ref()
    }

    pub fn isolated_config_directory(&self) -> Option<PathBuf> {
        self.access.isolated_claude_config_directory()
    }

    pub fn can_save_api_key(&self) -> bool {
        !self.api_key_draft.trim().is_empty()
    }

    /// Whether the typed name is a credential, which Engine keeps in the keychain whatever is
    /// ticked.
    pub fn variable_must_be_secret(&self) -> bool {
        AgentVariable::is_always_secret(self.variable_name.trim())
    }

    pub fn can_add_variable(&self) -> bool {
        !self.variable_name.trim().is_empty() && !self.variable_value.is_empty()
    }

    /// Whether there's something for a test request to authenticate with.
    pub fn can_test(&self) -> bool {
        self.state
            .as_ref()
            .is_some_and(|s| s.credential() != Credential::Missing)
    }

    /// Reads where things stand. A change that can't affect `claude` or its login (the key, say)
    /// passes `reusing_claude`, so no process runs for it.
    pub async fn refresh(&mut self, reusing_claude: bool, refreshing_shell: bool) {
        let previous = if reusing_claude {
            self.state.as_ref()
        } else {
            None
        };
        let (state, command) = tokio::join!(
            self.access.agent_sign_in(previous, refreshing_shell),
            self.access.claude_login_command(),
        );
        self.state = Some(state);
        self.login_command = command.ok();
    }

    /// Reads everything again, the login shell's variables included: after editing `~/.zshrc`
    /// or signing in from a terminal.
    pub async fn check_again(&mut self) {
        self.test_outcome = None;
        self.refresh(false, true).await;
    }

    /// Forgets what was typed, as the screen closes.
    pub fn discard_draft(&mut self) {
        self.api_key_draft.clear();
        self.variable_value.clear();
    }

    pub async fn save_api_key(&mut self) {
        let access = Arc::clone(&self.access);
        let saved = access.save_api_key(&self.api_key_draft).await;
        if saved.is_ok() {
            self.api_key_draft.clear();
        }
        self.performed(true, saved).await;
    }

    pub async fn remove_api_key(&mut self) {
        let removed = self.access.remove_api_key().await;
        self.performed(true, removed).await;
    }

    pub async fn set_claude_path(&mut self, path: Option<&Path>) {
        let set = self.access.set_claude_path(path).await;
        self.performed(true, set).await;
    }

    /// `None` is the user's own `~/.claude`.
    pub async fn set_config_directory(&mut self, directory: Option<&Path>) {
        let set = self.access.set_claude_config_directory(directory).await;
        self.performed(false, set).await;
    }

    /// Starts the add form with `name`: a preset's, or one to override from the login shell.
    pub fn prepare_variable(&mut self, name: &str, value: &str, is_secret: bool) {
        name.clone_into(&mut self.variable_name);
        value.clone_into(&mut self.variable_value);
        self.variable_is_secret = is_secret;
    }

    pub async fn add_variable(&mut self) {
        let is_secret = self.variable_is_secret || self.variable_must_be_secret();
        let added = self
            .access
            .set_agent_variable(&self.variable_name, &self.variable_value, is_secret)
            .await;
        if added.is_ok() {
            self.prepare_variable("", "", false);
        }
        self.performed(true, added).await;
    }

    pub async fn remove_variable(&mut self, name: &str) {
        let removed = self.access.remove_agent_variable(name).await;
        self.performed(true, removed).await;
    }

    pub async fn sign_out_of_claude(&mut self) {
        let signed_out = self.access.sign_out_of_claude().await;
        self.performed(false, signed_out).await;
    }

    /// What stops a `sign_in_with_claude` under way: the view keeps it, as the model is busy.
    pub fn sign_in_cancel(&self) -> SignInCancel {
        self.sign_in.clone()
    }

    /// Opens Claude Code's browser sign-in and waits for it; [`SignInCancel::cancel`] stops
    /// waiting.
    pub async fn sign_in_with_claude(&mut self) {
        if self.is_signing_in {
            return;
        }
        self.is_signing_in = true;
        // Only the sign-in is cancelled: the state is read again after it either way.
        let cancelled = self.sign_in.0.notified();
        let signed_in = tokio::select! {
            biased;
            () = cancelled => None,
            signed_in = self.access.sign_in_with_claude() => Some(signed_in),
        };
        if let Some(Err(error)) = signed_in {
            self.failure = Some(error);
        }
        self.test_outcome = None;
        self.refresh(false, false).await;
        self.is_signing_in = false;
    }

    /// Sends one real request with what agents would use.
    pub async fn test(&mut self) {
        if self.is_testing {
            return;
        }
        self.is_testing = true;
        self.test_outcome = None;
        self.test_outcome = Some(match self.access.test_agent_sign_in().await {
            Ok(()) => TestOutcome::Passed,
            Err(error) => TestOutcome::Failed(error),
        });
        self.is_testing = false;
    }

    /// After a change to the settings, reads them again; what was tested no longer applies.
    async fn performed(&mut self, reusing_claude: bool, change: Result<(), CrampetError>) {
        if let Err(error) = change {
            self.failure = Some(error);
        }
        self.test_outcome = None;
        self.refresh(reusing_claude, false).await;
    }
}
