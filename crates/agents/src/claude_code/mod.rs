//! `ClaudeCodeCLI`: runs agent turns on the Claude Code CLI, one `claude -p` child per turn
//! (ADR-0007), reading its stream-json output as it arrives (ADR-0012).

mod configuration;
mod decoding;
mod event;
mod login_status;
mod model;
mod result;
mod turn;

use std::collections::BTreeMap;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

use crampet_primitives::CrampetError;
use crampet_primitives::error::Code;
use crampet_primitives::wire::swift_duration;
use crampet_processes::{
    ProcessCommand, ProcessOutput, ProcessRunner, ProcessRunning, StopGrace, StreamingProcess,
};
use tracing::debug;
use uuid::Uuid;

pub use configuration::{
    Authentication, CloudProvider, Configuration, is_agent_variable, is_secret_agent_variable,
};
pub use event::{ClaudeCodeEvent, Content, McpServerStatus, Session, ToolResult};
pub use login_status::{LoginStatus, Method, Plan};
pub use model::ClaudeModel;
pub use result::{ClaudeCodeResult, Subtype, TerminalReason, Usage};
pub use turn::{Conversation, McpServer, SystemPrompt, Turn};

use crate::backend::{EventHandler, no_events};
use crate::directories::ensure_directory;

/// Runs agent turns on the Claude Code CLI. The only type that spawns `claude` (boundary 3).
#[derive(Debug, Clone)]
pub struct ClaudeCodeCli {
    pub configuration: Configuration,
    runner: Arc<dyn ProcessRunning>,
    /// The environment `claude` may inherit from (filtered by `configuration`).
    environment: BTreeMap<String, String>,
}

impl ClaudeCodeCli {
    /// On the real runner, inheriting from this process's environment.
    pub fn new(configuration: Configuration) -> Self {
        Self::with_runner(
            configuration,
            ProcessRunner::default(),
            std::env::vars().collect(),
        )
    }

    pub fn with_runner(
        configuration: Configuration,
        runner: impl ProcessRunning + 'static,
        environment: BTreeMap<String, String>,
    ) -> Self {
        Self {
            configuration,
            runner: Arc::new(runner),
            environment,
        }
    }

    /// Runs `turn` until Claude Code reports its result, passing every event to `on_event`.
    ///
    /// Returns the turn's result, failed turns included (`is_error`, e.g. a bad API key).
    /// `AGENT_BACKEND_UNAVAILABLE` when `claude` can't be started or exits without a result.
    ///
    /// Dropping the future interrupts the turn with SIGINT, like Ctrl-C, and terminates it if it
    /// hasn't exited after `interrupt_grace_period`. Its stdout is still read to the end, so the
    /// result Claude Code reports on its way out reaches `on_event` and its cost still counts.
    pub async fn run(
        &self,
        turn: &Turn,
        on_event: EventHandler,
    ) -> Result<ClaudeCodeResult, CrampetError> {
        let child = self.start(turn)?;
        debug!(
            executable = %self.configuration.executable.display(),
            auth = self.configuration.authentication.kind(),
            mcp_url = turn.mcp_server.as_ref().map(|server| server.url.as_str()),
            "claude started"
        );
        let lines = child.take_lines();
        let mut stop = StopOnDrop {
            child: Some(Arc::clone(&child)),
            grace: StopGrace {
                interrupt: self.configuration.interrupt_grace_period,
                ..StopGrace::default()
            },
        };
        // A task of its own, not the caller's: dropping the caller's future must not stop the
        // reading, since Claude Code still prints the result that carries the turn's cost.
        let reading = tokio::spawn(async move {
            let Some(mut lines) = lines else {
                return Ok(None);
            };
            let mut result = None;
            while let Some(line) = lines.next().await {
                let event = ClaudeCodeEvent::from_line(&line?);
                if let ClaudeCodeEvent::Finished(finished) = &event {
                    result = Some(finished.clone());
                }
                on_event(event).await;
            }
            Ok(result)
        });
        let read = reading.await.map_err(|error| {
            CrampetError::new(Code::Internal, format!("Reading `claude` failed: {error}"))
        });
        stop.child = None;
        let result = read??;
        let status = child.wait_for_exit().await;
        debug!(
            exit_status = status,
            subtype = result
                .as_ref()
                .and_then(|result| result.subtype.as_ref())
                .map(Subtype::as_str),
            "claude exited"
        );
        result.ok_or_else(|| no_result(status, turn))
    }

    /// Asks `claude auth status` whether the config directory has a login.
    /// `AGENT_BACKEND_UNAVAILABLE` when `claude` can't run or answers something else.
    pub async fn login_status(&self) -> Result<LoginStatus, CrampetError> {
        self.create_config_directory()?;
        let output = self
            .runner
            .run(
                &self.command(["auth", "status", "--json"], None),
                Some(Duration::from_secs(30)),
                false,
            )
            .await
            .map_err(|error| {
                unavailable(
                    &error,
                    "Can't run `claude auth status`",
                    "Install Claude Code, or check it runs",
                )
            })?;
        LoginStatus::from_status_json(&output.stdout).ok_or_else(|| {
            CrampetError::new(
                Code::AgentBackendUnavailable,
                format!(
                    "`claude auth status` answered something else: {}",
                    suffix(&output.stdout_text(), 500)
                ),
            )
            .with_hint("Update Claude Code")
        })
    }

    /// Runs `claude auth login`, which opens the browser and ends when the user has signed in
    /// there (ADR-0012). Crampet starts Anthropic's own command and never sees the token.
    /// Dropping the future stops it.
    ///
    /// Returns the login `claude auth status` reports afterwards. `TIMEOUT` when the browser
    /// sign-in isn't finished after `timeout` (600 s in Swift); `AGENT_BACKEND_UNAVAILABLE` when
    /// `claude` can't run or the sign-in fails.
    pub async fn sign_in(&self, timeout: Duration) -> Result<LoginStatus, CrampetError> {
        let hint = self.sign_in_hint();
        match self.run_auth("login", timeout, Some(&hint)).await {
            Err(error) if error.code == Code::Timeout => {
                return Err(CrampetError::new(
                    Code::Timeout,
                    format!(
                        "The sign-in wasn't finished in the browser within {}",
                        swift_duration::description(timeout)
                    ),
                )
                .with_hint(hint));
            }
            other => other?,
        }
        self.login_status().await
    }

    /// Runs `claude auth logout` for the config directory. `AGENT_BACKEND_UNAVAILABLE` when
    /// `claude` can't run or the sign-out fails.
    pub async fn sign_out(&self) -> Result<(), CrampetError> {
        self.run_auth("logout", Duration::from_secs(30), None).await
    }

    /// Asks `claude --version`: `2.1.289` for `2.1.289 (Claude Code)`.
    /// `AGENT_BACKEND_UNAVAILABLE` when `claude` can't run or answers something else.
    pub async fn version(&self) -> Result<String, CrampetError> {
        let output = self
            .runner
            .run(
                &self.command(["--version"], None),
                Some(Duration::from_secs(30)),
                true,
            )
            .await
            .map_err(|error| {
                unavailable(
                    &error,
                    "Can't run `claude --version`",
                    "Install Claude Code, or check it runs",
                )
            })?;
        let text = output.stdout_text();
        debug!(
            executable = %self.configuration.executable.display(),
            version = text.split_whitespace().next(),
            "claude version"
        );
        text.split_whitespace()
            .next()
            .filter(|word| word.chars().next().is_some_and(char::is_numeric))
            .map(str::to_owned)
            .ok_or_else(|| {
                CrampetError::new(
                    Code::AgentBackendUnavailable,
                    format!(
                        "`claude --version` answered something else: {}",
                        text.chars().take(200).collect::<String>()
                    ),
                )
                .with_hint("Update Claude Code")
            })
    }

    /// Checks that `claude` answers with the configuration's authentication by sending it a
    /// real, minimal request (a one-word answer from Haiku, no tools). For a Claude login it asks
    /// `claude auth status` first, which costs nothing, but a login it reports can still have
    /// expired (S5, finding 4), hence the request.
    ///
    /// Returns, for `ClaudeLogin`, what `claude auth status` reported. `AGENT_BACKEND_UNAVAILABLE`
    /// with what to do when there's no login or the request fails; `TIMEOUT` after `timeout`
    /// (90 s in Swift).
    pub async fn check_authentication(
        &self,
        timeout: Duration,
    ) -> Result<Option<LoginStatus>, CrampetError> {
        let login = if self.configuration.authentication == Authentication::ClaudeLogin {
            Some(self.login_status().await?)
        } else {
            None
        };
        if login.as_ref().is_some_and(|login| !login.is_logged_in) {
            return Err(CrampetError::new(
                Code::AgentBackendUnavailable,
                "Claude Code has no login",
            )
            .with_hint(format!(
                "Set ANTHROPIC_API_KEY, or sign in once with `{}`",
                self.configuration.login_command()
            )));
        }
        let directory = std::env::temp_dir().join(format!(
            "crampet-check-{}",
            Uuid::new_v4().hyphenated().to_string().to_uppercase()
        ));
        let _removed = RemoveOnDrop(directory.clone());
        let instruction = "Answer with the single word OK.";
        let turn = Turn {
            model: Some(ClaudeModel::HAIKU),
            system_prompt: Some(SystemPrompt::Replacing(instruction.to_owned())),
            max_turns: Some(1),
            ..Turn::new(instruction, directory)
        };
        // Dropping the turn on a timeout interrupts `claude`.
        let result = tokio::time::timeout(timeout, self.run(&turn, no_events()))
            .await
            .map_err(|_| {
                CrampetError::new(
                    Code::Timeout,
                    format!(
                        "Claude Code didn't answer within {}",
                        swift_duration::description(timeout)
                    ),
                )
                .with_hint("Check the network, then try again")
            })??;
        if !result.is_error {
            return Ok(login);
        }
        let reason = result
            .text
            .clone()
            .or_else(|| {
                result
                    .subtype
                    .as_ref()
                    .map(|subtype| subtype.as_str().to_owned())
            })
            .unwrap_or_else(|| "error".to_owned());
        Err(CrampetError::new(
            Code::AgentBackendUnavailable,
            format!("Claude Code couldn't answer: {reason}"),
        )
        .with_hint(
            self.configuration
                .authentication
                .failure_hint(&self.configuration.login_command()),
        ))
    }

    /// `claude <arguments>`, with only the environment the configuration allows.
    pub fn command<I, S>(&self, arguments: I, directory: Option<PathBuf>) -> ProcessCommand
    where
        I: IntoIterator<Item = S>,
        S: Into<String>,
    {
        ProcessCommand {
            environment: self.configuration.environment(&self.environment),
            inherits_environment: false,
            current_directory: directory,
            ..ProcessCommand::new(&self.configuration.executable, arguments)
        }
    }

    /// `claude` running `turn`: with `--bare`, unless it's a subscription login (OAuth), which
    /// `--bare` never reads.
    pub fn command_for(&self, turn: &Turn) -> Result<ProcessCommand, CrampetError> {
        let bare = self
            .configuration
            .authentication
            .is_bare()
            .then(|| "--bare".to_owned());
        let arguments: Vec<String> = bare.into_iter().chain(turn.arguments()?).collect();
        Ok(self.command(arguments, Some(turn.working_directory.clone())))
    }

    /// Prepares the config and working directories and starts `claude` on `turn`.
    fn start(&self, turn: &Turn) -> Result<Arc<dyn StreamingProcess>, CrampetError> {
        let claude = self.command_for(turn)?;
        self.create_config_directory()?;
        turn.prepare_working_directory()?;
        self.runner
            .start_streaming(&claude, Some(&turn.error_log_file()))
            .map(Arc::from)
            .map_err(|error| {
                unavailable(
                    &error,
                    "Can't start `claude`",
                    "Install Claude Code, or set its path in Crampet's settings",
                )
            })
    }

    fn sign_in_hint(&self) -> String {
        format!(
            "Try again, or sign in with `{}` in a terminal",
            self.configuration.login_command()
        )
    }

    async fn run_auth(
        &self,
        subcommand: &str,
        timeout: Duration,
        failure_hint: Option<&str>,
    ) -> Result<(), CrampetError> {
        self.create_config_directory()?;
        let output: ProcessOutput = self
            .runner
            .run(
                &self.command(["auth", subcommand], None),
                Some(timeout),
                false,
            )
            .await
            .map_err(|error| {
                if error.code == Code::Timeout {
                    error
                } else {
                    unavailable(
                        &error,
                        &format!("Can't run `claude auth {subcommand}`"),
                        "Install Claude Code, or check it runs",
                    )
                }
            })?;
        if output.succeeded() {
            return Ok(());
        }
        let error = CrampetError::new(Code::AgentBackendUnavailable, output.failure().message);
        Err(match failure_hint {
            Some(hint) => error.with_hint(hint),
            None => error,
        })
    }

    fn create_config_directory(&self) -> Result<(), CrampetError> {
        match &self.configuration.config_directory {
            Some(directory) => ensure_directory(directory),
            None => Ok(()),
        }
    }
}

/// `AGENT_BACKEND_UNAVAILABLE` for `error`, which happened while doing `action`.
#[track_caller]
fn unavailable(error: &CrampetError, action: &str, hint: &str) -> CrampetError {
    CrampetError::new(
        Code::AgentBackendUnavailable,
        format!("{action}: {}", error.message),
    )
    .with_hint(hint)
}

/// The error for a `claude` that exited with `status` without a result, ending with its stderr.
#[track_caller]
fn no_result(status: i32, turn: &Turn) -> CrampetError {
    let stderr = std::fs::read_to_string(turn.error_log_file()).unwrap_or_default();
    let detail = if stderr.is_empty() {
        String::new()
    } else {
        format!(": {}", suffix(&stderr, 1000))
    };
    CrampetError::new(
        Code::AgentBackendUnavailable,
        format!("`claude` exited with status {status} without a result{detail}"),
    )
}

/// The last `count` characters of `text`.
fn suffix(text: &str, count: usize) -> &str {
    let skip = text.chars().count().saturating_sub(count);
    text.char_indices()
        .nth(skip)
        .map_or("", |(index, _)| &text[index..])
}

/// Stops a turn's child when `run`'s future is dropped before the child's stdout ended.
struct StopOnDrop {
    child: Option<Arc<dyn StreamingProcess>>,
    grace: StopGrace,
}

impl Drop for StopOnDrop {
    fn drop(&mut self) {
        let Some(child) = self.child.take() else {
            return;
        };
        let grace = self.grace;
        // A drop can't wait, and stopping does.
        if let Ok(runtime) = tokio::runtime::Handle::try_current() {
            runtime.spawn(async move { child.stop_escalating(grace).await });
        } else {
            child.kill();
        }
    }
}

/// Removes a scratch directory on every way out.
struct RemoveOnDrop(PathBuf);

impl Drop for RemoveOnDrop {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}
