//! A child and everything it starts, stopped as one.
//!
//! - Unix: the child leads a process group of its own (or a session, when it detaches from the
//!   terminal), and every signal goes to the group, so grandchildren get it too. Swift's
//!   swift-subprocess signals only the child (`toProcessGroup: false`), which leaves them behind.
//! - Windows: the child is put in a Job Object; a graceful stop is `CTRL_BREAK_EVENT` to its console
//!   process group, and a kill is `TerminateJobObject`. Closing the job kills what's left
//!   (`JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE`).

use std::io;
use std::sync::atomic::{AtomicBool, Ordering};

use tokio::process::{Child, Command};

use crate::ffi;

/// How hard to ask a tree to stop.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Stop {
    /// SIGINT, like Ctrl-C; `CTRL_BREAK_EVENT` on Windows.
    Interrupt,
    /// SIGTERM; `CTRL_BREAK_EVENT` on Windows, which has nothing in between.
    Terminate,
    /// SIGKILL; `TerminateJobObject` on Windows.
    Kill,
}

#[derive(Debug)]
pub(crate) struct ProcessTree {
    /// Set once the tree was seen empty: from then on its group id (Unix) may name someone else's
    /// processes, so nothing is sent any more.
    gone: AtomicBool,
    #[cfg(unix)]
    group: rustix::process::Pid,
    #[cfg(windows)]
    job: ffi::Job,
    #[cfg(windows)]
    pid: u32,
}

impl ProcessTree {
    /// Sets `command` up so that its child can be adopted as a tree.
    pub(crate) fn prepare(command: &mut Command, detaches_from_terminal: bool) {
        // A group of its own: a terminal's Ctrl-C reaches only crampet, which stops its children
        // in order (a driver gets its shutdown request) rather than all of them dying at once. A
        // new session is a new group too.
        #[cfg(unix)]
        if detaches_from_terminal {
            ffi::start_session(command);
        } else {
            command.process_group(0);
        }
        #[cfg(windows)]
        {
            let _ = detaches_from_terminal;
            command.creation_flags(ffi::CREATE_NEW_PROCESS_GROUP);
        }
    }

    /// Adopts a just-spawned child, prepared with `prepare`.
    pub(crate) fn adopt(child: &Child) -> io::Result<Self> {
        let pid = child
            .id()
            .ok_or_else(|| io::Error::other("the child has already exited"))?;
        #[cfg(unix)]
        {
            let raw = i32::try_from(pid).map_err(io::Error::other)?;
            let group =
                rustix::process::Pid::from_raw(raw).ok_or_else(|| io::Error::other("pid 0"))?;
            Ok(Self {
                gone: AtomicBool::new(false),
                group,
            })
        }
        #[cfg(windows)]
        {
            let handle = child
                .raw_handle()
                .ok_or_else(|| io::Error::other("no process handle"))?;
            let job = ffi::Job::new()?;
            job.assign(handle)?;
            Ok(Self {
                gone: AtomicBool::new(false),
                job,
                pid,
            })
        }
    }

    /// Sends `stop` to every process in the tree, unless it's empty.
    pub(crate) fn signal(&self, stop: Stop) {
        if self.is_empty() {
            return;
        }
        #[cfg(unix)]
        {
            use rustix::process::{Signal, kill_process_group};
            let signal = match stop {
                Stop::Interrupt => Signal::INT,
                Stop::Terminate => Signal::TERM,
                Stop::Kill => Signal::KILL,
            };
            let _ = kill_process_group(self.group, signal);
        }
        #[cfg(windows)]
        match stop {
            Stop::Interrupt | Stop::Terminate => ffi::break_console_group(self.pid),
            Stop::Kill => self.job.terminate(1),
        }
    }

    /// Whether no process of the tree is left, zombies included: a group keeps an unreaped
    /// member, so this is only true once the child has been waited for.
    pub(crate) fn is_empty(&self) -> bool {
        if self.gone.load(Ordering::Acquire) {
            return true;
        }
        #[cfg(unix)]
        let empty = matches!(
            rustix::process::test_kill_process_group(self.group),
            Err(rustix::io::Errno::SRCH)
        );
        #[cfg(windows)]
        let empty = self.job.active_processes() == 0;
        if empty {
            self.gone.store(true, Ordering::Release);
        }
        empty
    }
}

/// Exit code as Swift reports it: the status, or 128 + signal when killed by one. Windows has no
/// signals: a tree killed through its job exits with the code `TerminateJobObject` was given.
pub(crate) fn exit_code(status: std::process::ExitStatus) -> i32 {
    #[cfg(unix)]
    {
        use std::os::unix::process::ExitStatusExt;
        status
            .code()
            .or_else(|| status.signal().map(|s| 128 + s))
            .unwrap_or(-1)
    }
    #[cfg(windows)]
    {
        status.code().unwrap_or(-1)
    }
}
