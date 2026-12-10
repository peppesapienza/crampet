//! `AgentSignInModel.swift`.

use std::fmt;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use crampet_engine::AgentSignIn;
use crampet_engine::sign_in::{AgentVariable, Credential};
use crampet_primitives::CrampetError;
use tokio::sync::Notify;

use super::AgentAccess;
use crate::step::Step;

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
        self.begin_refresh(reusing_claude, refreshing_shell)
            .run(self)
            .await;
    }

    pub fn begin_refresh(&mut self, reusing_claude: bool, refreshing_shell: bool) -> Step<Self> {
        let previous = if reusing_claude {
            self.state.clone()
        } else {
            None
        };
        let access = Arc::clone(&self.access);
        Step::then(
            async move {
                tokio::join!(
                    access.agent_sign_in(previous.as_ref(), refreshing_shell),
                    access.claude_login_command(),
                )
            },
            |model: &mut Self, (state, command)| {
                model.state = Some(state);
                model.login_command = command.ok();
            },
        )
    }

    /// Reads everything again, the login shell's variables included: after editing `~/.zshrc`
    /// or signing in from a terminal.
    pub async fn check_again(&mut self) {
        self.begin_check_again().run(self).await;
    }

    pub fn begin_check_again(&mut self) -> Step<Self> {
        self.test_outcome = None;
        self.begin_refresh(false, true)
    }

    /// Forgets what was typed, as the screen closes.
    pub fn discard_draft(&mut self) {
        self.api_key_draft.clear();
        self.variable_value.clear();
    }

    pub async fn save_api_key(&mut self) {
        self.begin_save_api_key().run(self).await;
    }

    pub fn begin_save_api_key(&mut self) -> Step<Self> {
        let (access, key) = (Arc::clone(&self.access), self.api_key_draft.clone());
        Step::wait(
            async move { access.save_api_key(&key).await },
            |model: &mut Self, saved| {
                if saved.is_ok() {
                    model.api_key_draft.clear();
                }
                model.performed(true, saved)
            },
        )
    }

    pub async fn remove_api_key(&mut self) {
        self.begin_remove_api_key().run(self).await;
    }

    pub fn begin_remove_api_key(&mut self) -> Step<Self> {
        let access = Arc::clone(&self.access);
        Self::changing(true, async move { access.remove_api_key().await })
    }

    pub async fn set_claude_path(&mut self, path: Option<&Path>) {
        self.begin_set_claude_path(path).run(self).await;
    }

    pub fn begin_set_claude_path(&mut self, path: Option<&Path>) -> Step<Self> {
        let (access, path) = (Arc::clone(&self.access), path.map(Path::to_path_buf));
        Self::changing(true, async move {
            access.set_claude_path(path.as_deref()).await
        })
    }

    /// `None` is the user's own `~/.claude`.
    pub async fn set_config_directory(&mut self, directory: Option<&Path>) {
        self.begin_set_config_directory(directory).run(self).await;
    }

    pub fn begin_set_config_directory(&mut self, directory: Option<&Path>) -> Step<Self> {
        let access = Arc::clone(&self.access);
        let directory = directory.map(Path::to_path_buf);
        Self::changing(false, async move {
            access
                .set_claude_config_directory(directory.as_deref())
                .await
        })
    }

    /// Starts the add form with `name`: a preset's, or one to override from the login shell.
    pub fn prepare_variable(&mut self, name: &str, value: &str, is_secret: bool) {
        name.clone_into(&mut self.variable_name);
        value.clone_into(&mut self.variable_value);
        self.variable_is_secret = is_secret;
    }

    pub async fn add_variable(&mut self) {
        self.begin_add_variable().run(self).await;
    }

    pub fn begin_add_variable(&mut self) -> Step<Self> {
        let is_secret = self.variable_is_secret || self.variable_must_be_secret();
        let access = Arc::clone(&self.access);
        let (name, value) = (self.variable_name.clone(), self.variable_value.clone());
        Step::wait(
            async move { access.set_agent_variable(&name, &value, is_secret).await },
            |model: &mut Self, added| {
                if added.is_ok() {
                    model.prepare_variable("", "", false);
                }
                model.performed(true, added)
            },
        )
    }

    pub async fn remove_variable(&mut self, name: &str) {
        self.begin_remove_variable(name).run(self).await;
    }

    pub fn begin_remove_variable(&mut self, name: &str) -> Step<Self> {
        let (access, name) = (Arc::clone(&self.access), name.to_owned());
        Self::changing(
            true,
            async move { access.remove_agent_variable(&name).await },
        )
    }

    pub async fn sign_out_of_claude(&mut self) {
        self.begin_sign_out_of_claude().run(self).await;
    }

    pub fn begin_sign_out_of_claude(&mut self) -> Step<Self> {
        let access = Arc::clone(&self.access);
        Self::changing(false, async move { access.sign_out_of_claude().await })
    }

    /// What stops a `sign_in_with_claude` under way: the view keeps it, as the model is busy.
    pub fn sign_in_cancel(&self) -> SignInCancel {
        self.sign_in.clone()
    }

    /// Opens Claude Code's browser sign-in and waits for it; [`SignInCancel::cancel`] stops
    /// waiting.
    pub async fn sign_in_with_claude(&mut self) {
        self.begin_sign_in_with_claude().run(self).await;
    }

    pub fn begin_sign_in_with_claude(&mut self) -> Step<Self> {
        if self.is_signing_in {
            return Step::Done;
        }
        self.is_signing_in = true;
        // Made now, so a cancel before the job first runs still stops it.
        let cancelled = Arc::clone(&self.sign_in.0).notified_owned();
        let access = Arc::clone(&self.access);
        Step::wait(
            async move {
                // Only the sign-in is cancelled: the state is read again after it either way.
                tokio::select! {
                    biased;
                    () = cancelled => None,
                    signed_in = access.sign_in_with_claude() => Some(signed_in),
                }
            },
            |model: &mut Self, signed_in| {
                if let Some(Err(error)) = signed_in {
                    model.failure = Some(error);
                }
                model.test_outcome = None;
                model
                    .begin_refresh(false, false)
                    .and_then(|model: &mut Self| {
                        model.is_signing_in = false;
                        Step::Done
                    })
            },
        )
    }

    /// Sends one real request with what agents would use.
    pub async fn test(&mut self) {
        self.begin_test().run(self).await;
    }

    pub fn begin_test(&mut self) -> Step<Self> {
        if self.is_testing {
            return Step::Done;
        }
        self.is_testing = true;
        self.test_outcome = None;
        let access = Arc::clone(&self.access);
        Step::then(
            async move { access.test_agent_sign_in().await },
            |model: &mut Self, tested| {
                model.test_outcome = Some(match tested {
                    Ok(()) => TestOutcome::Passed,
                    Err(error) => TestOutcome::Failed(error),
                });
                model.is_testing = false;
            },
        )
    }

    /// Waits on a change to the settings, then reads them again.
    fn changing(
        reusing_claude: bool,
        change: impl Future<Output = Result<(), CrampetError>> + Send + 'static,
    ) -> Step<Self> {
        Step::wait(change, move |model: &mut Self, changed| {
            model.performed(reusing_claude, changed)
        })
    }

    /// After a change to the settings, reads them again; what was tested no longer applies.
    fn performed(&mut self, reusing_claude: bool, change: Result<(), CrampetError>) -> Step<Self> {
        if let Err(error) = change {
            self.failure = Some(error);
        }
        self.test_outcome = None;
        self.begin_refresh(reusing_claude, false)
    }
}
