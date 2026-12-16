//! A long-running child of `ProcessRunner`, stopped with its whole tree.

use std::path::Path;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use async_trait::async_trait;
use crampet_primitives::error::Code;
use crampet_primitives::{CrampetError, SecretRedaction};
use tokio::sync::watch;
use tokio::time::{Instant, sleep, timeout_at};

use crate::redacting_log::OutputLog;
use crate::runner::create;
use crate::running::{Lines, RunningProcess, StopGrace, StreamingProcess};
use crate::tree::{ProcessTree, Stop};

/// One task owns the child until it is reaped and reports its exit code through `exit`, after
/// its output has been drained, so a log or `lines` is complete when `wait_for_exit` returns.
#[derive(Debug)]
pub(crate) struct TreeChild {
    pid: u32,
    tree: Arc<ProcessTree>,
    exit: watch::Receiver<Option<i32>>,
    lines: Mutex<Option<Lines>>,
    log: Option<Arc<Mutex<OutputLog>>>,
}

impl TreeChild {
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
            lines: Mutex::new(lines),
            log: None,
        }
    }

    pub(crate) fn logging_to(mut self, log: Option<Arc<Mutex<OutputLog>>>) -> Self {
        self.log = log;
        self
    }
}

#[async_trait]
impl RunningProcess for TreeChild {
    fn pid(&self) -> u32 {
        self.pid
    }

    fn is_running(&self) -> bool {
        self.exit.borrow().is_none()
    }

    fn interrupt(&self) {
        self.tree.signal(Stop::Interrupt);
    }

    fn terminate(&self) {
        self.tree.signal(Stop::Terminate);
    }

    fn kill(&self) {
        self.tree.signal(Stop::Kill);
    }

    async fn wait_for_exit(&self) -> i32 {
        wait(self.exit.clone()).await
    }

    /// Each step waits for the whole tree, not just the child: a grandchild that ignores SIGINT
    /// is still escalated to SIGKILL after the child has gone.
    ///
    /// Runs in a task of its own, so dropping this future doesn't cut the grace short: Rust's form
    /// of Swift's "ignores task cancellation".
    async fn stop_escalating(&self, grace: StopGrace) {
        let (tree, exit) = (self.tree.clone(), self.exit.clone());
        let stopping = tokio::spawn(async move {
            for (stop, grace) in [
                (Stop::Interrupt, grace.interrupt),
                (Stop::Terminate, grace.terminate),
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

    fn redirect_output(
        &self,
        output: Option<&Path>,
        redaction: &SecretRedaction,
    ) -> Result<(), CrampetError> {
        let Some(log) = &self.log else {
            return Err(CrampetError::new(
                Code::Internal,
                "This process wasn't started with an output file",
            ));
        };
        let file = output.map(create).transpose()?;
        log.lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .switch(file, redaction);
        Ok(())
    }

    fn is_tree_gone(&self) -> bool {
        !self.is_running() && self.tree.is_empty()
    }
}

impl StreamingProcess for TreeChild {
    fn take_lines(&self) -> Option<Lines> {
        self.lines
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .take()
    }
}

async fn wait(mut exit: watch::Receiver<Option<i32>>) -> i32 {
    match exit.wait_for(Option::is_some).await {
        Ok(code) => code.unwrap_or(-1),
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
/// group forever, and an unbounded wait hung there (measured on Linux, #272).
pub(crate) async fn killed(tree: &ProcessTree, exit: watch::Receiver<Option<i32>>) {
    wait(exit.clone()).await;
    tree_gone(tree, exit, Instant::now() + KILL_SETTLE).await;
}

const KILL_SETTLE: Duration = Duration::from_secs(1);
