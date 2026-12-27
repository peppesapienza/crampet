//! The runner and the running child as traits, so tests can substitute
//! fakes (13 §5).

use std::fmt::Debug;
use std::path::Path;
use std::time::Duration;

use async_trait::async_trait;
use crampet_primitives::error::Code;
use crampet_primitives::{CrampetError, SecretRedaction};
use tokio::sync::mpsc;

use crate::command::{ProcessCommand, ProcessOutput};

/// Runs subprocesses. [`ProcessRunner`](crate::ProcessRunner) is the real one; tests substitute a
/// fake that replays recorded output.
#[async_trait]
pub trait ProcessRunning: Send + Sync + Debug {
    /// Runs `command` to completion and captures its output.
    ///
    /// `TIMEOUT` after `timeout`, once the child is stopped; `PROCESS_FAILED` on a non-zero exit
    /// when `check`, or when the executable can't be launched. Dropping the future is
    /// cancellation: it stops the child too.
    async fn run(
        &self,
        command: &ProcessCommand,
        timeout: Option<Duration>,
        check: bool,
    ) -> Result<ProcessOutput, CrampetError>;

    /// Starts a long-running child that writes stdout and stderr to `output` (created or
    /// truncated; discarded when `None`), each line with `redaction`'s secrets shown as
    /// `${secrets.NAME}`. Returns once the child has been spawned.
    fn start(
        &self,
        command: &ProcessCommand,
        output: Option<&Path>,
        redaction: &SecretRedaction,
    ) -> Result<Box<dyn RunningProcess>, CrampetError>;

    /// Starts a long-running child whose stdout is read through `take_lines`; stderr goes to
    /// `error_output` (created or truncated; discarded when `None`).
    fn start_streaming(
        &self,
        command: &ProcessCommand,
        error_output: Option<&Path>,
    ) -> Result<Box<dyn StreamingProcess>, CrampetError>;

    /// `run` that fails with `PROCESS_FAILED` on a non-zero exit (Swift's `run(_:timeout:)`).
    async fn run_checked(
        &self,
        command: &ProcessCommand,
        timeout: Option<Duration>,
    ) -> Result<ProcessOutput, CrampetError> {
        self.run(command, timeout, true).await
    }
}

/// How long [`RunningProcess::stop_escalating`] waits at each step. The defaults are Swift's.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct StopGrace {
    /// After the interrupt, before SIGTERM.
    pub interrupt: Duration,
    /// After SIGTERM, before SIGKILL.
    pub terminate: Duration,
}

impl Default for StopGrace {
    fn default() -> Self {
        Self {
            interrupt: Duration::from_secs(10),
            terminate: Duration::from_secs(5),
        }
    }
}

/// A child started with `ProcessRunning::start` or `start_streaming`.
#[async_trait]
pub trait RunningProcess: Send + Sync + Debug {
    fn pid(&self) -> u32;
    fn is_running(&self) -> bool;
    /// SIGINT, like Ctrl-C (`xcodebuild` and `simctl io recordVideo` stop gracefully).
    fn interrupt(&self);
    fn terminate(&self);
    fn kill(&self);
    /// The exit code (128 + signal when killed by one) once the child has exited and its output
    /// has been drained.
    async fn wait_for_exit(&self) -> i32;

    /// Like `wait_for_exit`, but `None` after `timeout`.
    async fn wait_for_exit_timeout(&self, timeout: Duration) -> Option<i32> {
        tokio::time::timeout(timeout, self.wait_for_exit())
            .await
            .ok()
    }

    /// Stops the child like Ctrl-C, escalating if it doesn't listen: SIGINT, then SIGTERM after
    /// `grace.interrupt`, then SIGKILL after `grace.terminate`. Returns once it has exited.
    ///
    /// [`ProcessRunner`](crate::ProcessRunner)'s children signal and wait for their whole tree,
    /// and finish the stop even when this future is dropped.
    async fn stop_escalating(&self, grace: StopGrace) {
        let pid = self.pid();
        self.interrupt();
        if self.wait_for_exit_timeout(grace.interrupt).await.is_some() {
            tracing::debug!(pid, "process stopped after interrupt");
            return;
        }
        self.terminate();
        if self.wait_for_exit_timeout(grace.terminate).await.is_some() {
            tracing::debug!(pid, "process stopped after terminate");
            return;
        }
        tracing::debug!(pid, "process stopped with kill");
        self.kill();
        self.wait_for_exit().await;
    }

    /// Writes the child's output to `output` from its next line on (created or truncated), hiding
    /// `redaction`'s secrets and every one hidden so far, as a line can come late. `None` drops the
    /// output and lets go of the secrets: whoever gives it an output again hides them again. Only
    /// for a child started with an output file.
    fn redirect_output(
        &self,
        output: Option<&Path>,
        redaction: &SecretRedaction,
    ) -> Result<(), CrampetError> {
        let _ = (output, redaction);
        Err(CrampetError::new(
            Code::Unsupported,
            "This process's output can't be redirected",
        ))
    }

    /// Whether the child and everything it started are gone. A fake has no tree: its child is.
    fn is_tree_gone(&self) -> bool {
        !self.is_running()
    }
}

/// A child whose stdout is read line by line, started with `ProcessRunning::start_streaming`.
pub trait StreamingProcess: RunningProcess {
    /// Stdout split on LF only, without the terminator, so NDJSON records whose strings contain
    /// U+2028 or U+2029 stay whole. A final line without a terminator is delivered too. Lines are
    /// buffered until read; after a line over the runner's limit, `PROCESS_FAILED` ends them.
    ///
    /// Single consumer: `None` after the first call.
    fn take_lines(&self) -> Option<Lines>;
}

/// A streaming child's stdout lines.
#[derive(Debug)]
pub struct Lines(mpsc::UnboundedReceiver<Result<String, CrampetError>>);

impl Lines {
    /// Lines a fake child sends through `receiver`.
    pub fn new(receiver: mpsc::UnboundedReceiver<Result<String, CrampetError>>) -> Self {
        Self(receiver)
    }

    /// The next line; `None` once stdout has closed or after an error.
    pub async fn next(&mut self) -> Option<Result<String, CrampetError>> {
        self.0.recv().await
    }
}
