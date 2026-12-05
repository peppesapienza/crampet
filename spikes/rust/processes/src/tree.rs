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
    job: windows::Job,
    #[cfg(windows)]
    pid: u32,
}

impl ProcessTree {
    /// Sets `command` up so that its child can be adopted as a tree.
    pub(crate) fn prepare(command: &mut Command, detaches_from_terminal: bool) {
        #[cfg(unix)]
        if detaches_from_terminal {
            // A new session is a new process group too. std's `setsid` is unstable (#105376), so
            // this is the one `unsafe` the crate needs on Unix.
            #[allow(unsafe_code)]
            unsafe {
                command.pre_exec(|| {
                    rustix::process::setsid()
                        .map(|_| ())
                        .map_err(io::Error::from)
                });
            }
        } else {
            command.process_group(0);
        }
        #[cfg(windows)]
        {
            let _ = detaches_from_terminal;
            command.creation_flags(windows::CREATE_NEW_PROCESS_GROUP);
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
            let job = windows::Job::new()?;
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
            Stop::Interrupt | Stop::Terminate => windows::break_console_group(self.pid),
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

#[cfg(windows)]
#[allow(unsafe_code)]
mod windows {
    //! Job Objects through `windows-sys`. Every call is `unsafe` FFI; nothing here could be
    //! tested without a Windows machine (#272's open items).
    use std::io;
    use std::mem::{size_of, zeroed};
    use std::os::windows::io::RawHandle;
    use std::ptr::null;

    use windows_sys::Win32::Foundation::{CloseHandle, HANDLE};
    use windows_sys::Win32::System::Console::{CTRL_BREAK_EVENT, GenerateConsoleCtrlEvent};
    use windows_sys::Win32::System::JobObjects::{
        AssignProcessToJobObject, CreateJobObjectW, JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE,
        JOBOBJECT_BASIC_ACCOUNTING_INFORMATION, JOBOBJECT_EXTENDED_LIMIT_INFORMATION,
        JobObjectBasicAccountingInformation, JobObjectExtendedLimitInformation,
        QueryInformationJobObject, SetInformationJobObject, TerminateJobObject,
    };
    pub(super) use windows_sys::Win32::System::Threading::CREATE_NEW_PROCESS_GROUP;

    #[derive(Debug)]
    pub(super) struct Job(HANDLE);

    // A job handle is a kernel handle: usable from any thread.
    unsafe impl Send for Job {}
    unsafe impl Sync for Job {}

    impl Job {
        pub(super) fn new() -> io::Result<Self> {
            let handle = unsafe { CreateJobObjectW(null(), null()) };
            if handle.is_null() {
                return Err(io::Error::last_os_error());
            }
            let job = Self(handle);
            let mut limits: JOBOBJECT_EXTENDED_LIMIT_INFORMATION = unsafe { zeroed() };
            limits.BasicLimitInformation.LimitFlags = JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE;
            let ok = unsafe {
                SetInformationJobObject(
                    job.0,
                    JobObjectExtendedLimitInformation,
                    (&raw const limits).cast(),
                    u32::try_from(size_of::<JOBOBJECT_EXTENDED_LIMIT_INFORMATION>()).unwrap(),
                )
            };
            if ok == 0 {
                return Err(io::Error::last_os_error());
            }
            Ok(job)
        }

        /// Processes the child starts from now on join the job too. One it started before this
        /// call isn't in it: spawning suspended would close that gap (open item).
        pub(super) fn assign(&self, process: RawHandle) -> io::Result<()> {
            if unsafe { AssignProcessToJobObject(self.0, process.cast()) } == 0 {
                return Err(io::Error::last_os_error());
            }
            Ok(())
        }

        pub(super) fn terminate(&self, exit_code: u32) {
            unsafe { TerminateJobObject(self.0, exit_code) };
        }

        pub(super) fn active_processes(&self) -> u32 {
            let mut info: JOBOBJECT_BASIC_ACCOUNTING_INFORMATION = unsafe { zeroed() };
            let ok = unsafe {
                QueryInformationJobObject(
                    self.0,
                    JobObjectBasicAccountingInformation,
                    (&raw mut info).cast(),
                    u32::try_from(size_of::<JOBOBJECT_BASIC_ACCOUNTING_INFORMATION>()).unwrap(),
                    std::ptr::null_mut(),
                )
            };
            if ok == 0 { 0 } else { info.ActiveProcesses }
        }
    }

    /// Only reaches a console child that shares this process's console (open item).
    pub(super) fn break_console_group(pid: u32) {
        unsafe { GenerateConsoleCtrlEvent(CTRL_BREAK_EVENT, pid) };
    }

    impl Drop for Job {
        /// Kills whatever is left in the job (`KILL_ON_JOB_CLOSE`).
        fn drop(&mut self) {
            unsafe { CloseHandle(self.0) };
        }
    }
}
