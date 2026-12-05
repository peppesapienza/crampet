use std::sync::Arc;
use std::time::Duration;

use tokio::sync::{mpsc, watch};
use tokio::time::{Instant, sleep, timeout_at};

use crate::error::CrampetError;
use crate::tree::{ProcessTree, Stop};

/// A child started with `ProcessRunner::start` or `start_streaming` (`RunningProcess` and
/// `StreamingProcess` in Swift; one type here, with `take_lines` empty for `start`).
#[derive(Debug)]
pub struct RunningProcess {
    pid: u32,
    tree: Arc<ProcessTree>,
    exit: watch::Receiver<Option<i32>>,
    lines: Option<Lines>,
}

/// Stdout split on LF only, without the terminator; a final line without one is delivered too.
/// Ends after an error (a line over the limit).
#[derive(Debug)]
pub struct Lines(pub(crate) mpsc::UnboundedReceiver<Result<String, CrampetError>>);

impl Lines {
    pub async fn next(&mut self) -> Option<Result<String, CrampetError>> {
        self.0.recv().await
    }
}

impl RunningProcess {
    pub(crate) fn new(
        pid: u32,
        tree: Arc<ProcessTree>,
        exit: watch::Receiver<Option<i32>>,
        lines: Option<Lines>,
    ) -> Self {
        Self {
            pid,
            tree,
            exit,
            lines,
        }
    }

    pub fn pid(&self) -> u32 {
        self.pid
    }

    /// Single consumer: `None` after the first call, and always for `start`.
    pub fn take_lines(&mut self) -> Option<Lines> {
        self.lines.take()
    }

    pub fn is_running(&self) -> bool {
        self.exit.borrow().is_none()
    }

    pub fn interrupt(&self) {
        self.tree.signal(Stop::Interrupt);
    }

    pub fn terminate(&self) {
        self.tree.signal(Stop::Terminate);
    }

    pub fn kill(&self) {
        self.tree.signal(Stop::Kill);
    }

    /// The child's exit code once it has exited and its output has been drained.
    pub async fn wait_for_exit(&self) -> i32 {
        wait(self.exit.clone()).await
    }

    /// Like `wait_for_exit`, but `None` after `timeout`.
    pub async fn wait_for_exit_timeout(&self, timeout: Duration) -> Option<i32> {
        tokio::time::timeout(timeout, self.wait_for_exit())
            .await
            .ok()
    }

    /// SIGINT to the whole tree, then SIGTERM after `interrupt_grace`, then SIGKILL after
    /// `terminate_grace`; each step waits for the whole tree, not just the child. Returns once
    /// the tree is gone.
    ///
    /// Runs in a task of its own: dropping this future doesn't cut the grace short, as Swift's
    /// ignores task cancellation.
    pub async fn stop_escalating(&self, interrupt_grace: Duration, terminate_grace: Duration) {
        let (tree, exit) = (self.tree.clone(), self.exit.clone());
        let stopping = tokio::spawn(async move {
            for (stop, grace) in [
                (Stop::Interrupt, interrupt_grace),
                (Stop::Terminate, terminate_grace),
            ] {
                tree.signal(stop);
                if tree_gone(&tree, exit.clone(), Instant::now() + grace).await {
                    return;
                }
            }
            tree.signal(Stop::Kill);
            killed(&tree, exit).await;
        });
        let _ = stopping.await;
    }

    /// Whether the whole tree is gone, child included (as opposed to `is_running`).
    pub fn is_tree_gone(&self) -> bool {
        !self.is_running() && self.tree.is_empty()
    }
}

async fn wait(mut exit: watch::Receiver<Option<i32>>) -> i32 {
    match exit.wait_for(Option::is_some).await {
        Ok(code) => code.expect("waited for Some"),
        // The owning task ended without a code: it was dropped with the runtime.
        Err(_) => -1,
    }
}

/// Waits until the child has exited and no process of its tree is left, or `deadline`.
pub(crate) async fn tree_gone(
    tree: &ProcessTree,
    exit: watch::Receiver<Option<i32>>,
    deadline: Instant,
) -> bool {
    if timeout_at(deadline, wait(exit)).await.is_err() {
        return false;
    }
    loop {
        if tree.is_empty() {
            return true;
        }
        if Instant::now() >= deadline {
            return false;
        }
        sleep(Duration::from_millis(10)).await;
    }
}

/// After SIGKILL: waits for the child, which can't outlive it, then for the rest of the tree, but
/// only for `KILL_SETTLE`. A killed grandchild is reaped by init; under an init that never reaps
/// (a container whose PID 1 is a plain program, run without `--init`) it stays a zombie in the
/// group forever, and an unbounded wait hung there (measured on Linux).
pub(crate) async fn killed(tree: &ProcessTree, exit: watch::Receiver<Option<i32>>) {
    wait(exit.clone()).await;
    tree_gone(tree, exit, Instant::now() + KILL_SETTLE).await;
}

const KILL_SETTLE: Duration = Duration::from_secs(1);
