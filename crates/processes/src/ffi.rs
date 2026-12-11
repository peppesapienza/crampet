//! The crate's only `unsafe`: `setsid` before `exec` on Unix, and Job Objects on Windows. The
//! workspace denies `unsafe_code`; this module alone allows it, each block with its SAFETY
//! argument (#294 leaves the owner to confirm the scope).
#![allow(unsafe_code, reason = "one of the FFI modules D78 allows `unsafe` in")]

#[cfg(unix)]
pub(crate) use unix::start_session;
#[cfg(windows)]
pub(crate) use windows::{CREATE_NEW_PROCESS_GROUP, Job, break_console_group};

#[cfg(unix)]
mod unix {
    use std::io;

    use tokio::process::Command;

    /// Starts the child in a session of its own, with no controlling terminal. std's
    /// `CommandExt::setsid` is unstable (rust-lang/rust#105376), hence `pre_exec`.
    pub(crate) fn start_session(command: &mut Command) {
        // SAFETY: the closure runs in the forked child before `exec`, where only
        // async-signal-safe calls are allowed. It calls `setsid(2)`, which is, through rustix's
        // raw syscall, and allocates nothing: `io::Error::from(Errno)` holds the raw code.
        unsafe {
            command.pre_exec(|| {
                rustix::process::setsid()
                    .map(|_| ())
                    .map_err(io::Error::from)
            });
        }
    }
}

#[cfg(windows)]
mod windows {
    //! Job Objects through `windows-sys`. Compiled for `x86_64-pc-windows-msvc`; it first runs in
    //! the Windows job of rust.yml (#272's open items).
    use std::io;
    use std::mem::{size_of, zeroed};
    use std::os::windows::io::RawHandle;
    use std::ptr::{null, null_mut};

    use windows_sys::Win32::Foundation::{CloseHandle, HANDLE};
    use windows_sys::Win32::System::Console::{CTRL_BREAK_EVENT, GenerateConsoleCtrlEvent};
    use windows_sys::Win32::System::JobObjects::{
        AssignProcessToJobObject, CreateJobObjectW, JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE,
        JOBOBJECT_BASIC_ACCOUNTING_INFORMATION, JOBOBJECT_EXTENDED_LIMIT_INFORMATION,
        JobObjectBasicAccountingInformation, JobObjectExtendedLimitInformation,
        QueryInformationJobObject, SetInformationJobObject, TerminateJobObject,
    };
    pub(crate) use windows_sys::Win32::System::Threading::CREATE_NEW_PROCESS_GROUP;

    /// An owned job handle; closing it kills whatever is left in the job (`KILL_ON_JOB_CLOSE`).
    #[derive(Debug)]
    pub(crate) struct Job(HANDLE);

    // SAFETY: a job handle is a kernel handle, valid from any thread; `Job` only passes it to
    // thread-safe Win32 calls and closes it once, in `drop`.
    unsafe impl Send for Job {}
    // SAFETY: as above; no call through `&Job` mutates Rust-side state.
    unsafe impl Sync for Job {}

    impl Job {
        pub(crate) fn new() -> io::Result<Self> {
            // SAFETY: null security attributes and name are documented as valid (an unnamed job
            // with default security).
            let handle = unsafe { CreateJobObjectW(null(), null()) };
            if handle.is_null() {
                return Err(io::Error::last_os_error());
            }
            let job = Self(handle);
            // SAFETY: a plain C struct of integers, for which all zeroes is a valid value.
            let mut limits: JOBOBJECT_EXTENDED_LIMIT_INFORMATION = unsafe { zeroed() };
            limits.BasicLimitInformation.LimitFlags = JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE;
            let size = u32::try_from(size_of::<JOBOBJECT_EXTENDED_LIMIT_INFORMATION>())
                .map_err(io::Error::other)?;
            // SAFETY: `job.0` is a live job handle; the pointer and size describe `limits`, which
            // outlives the call, of the type the information class names.
            let ok = unsafe {
                SetInformationJobObject(
                    job.0,
                    JobObjectExtendedLimitInformation,
                    (&raw const limits).cast(),
                    size,
                )
            };
            if ok == 0 {
                return Err(io::Error::last_os_error());
            }
            Ok(job)
        }

        /// Processes the child starts from now on join the job too. One it started before this
        /// call isn't in it: spawning suspended would close that gap (open item).
        pub(crate) fn assign(&self, process: RawHandle) -> io::Result<()> {
            // SAFETY: both handles are live: the job is ours, and `process` is the handle of a
            // child tokio still owns.
            if unsafe { AssignProcessToJobObject(self.0, process.cast()) } == 0 {
                return Err(io::Error::last_os_error());
            }
            Ok(())
        }

        pub(crate) fn terminate(&self, exit_code: u32) {
            // SAFETY: `self.0` is a live job handle.
            unsafe { TerminateJobObject(self.0, exit_code) };
        }

        pub(crate) fn active_processes(&self) -> u32 {
            // SAFETY: a plain C struct of integers, for which all zeroes is a valid value.
            let mut info: JOBOBJECT_BASIC_ACCOUNTING_INFORMATION = unsafe { zeroed() };
            let Ok(size) = u32::try_from(size_of::<JOBOBJECT_BASIC_ACCOUNTING_INFORMATION>())
            else {
                return 0;
            };
            // SAFETY: `self.0` is a live job handle; the pointer and size describe `info`, of the
            // type the information class names; the returned-length pointer may be null.
            let ok = unsafe {
                QueryInformationJobObject(
                    self.0,
                    JobObjectBasicAccountingInformation,
                    (&raw mut info).cast(),
                    size,
                    null_mut(),
                )
            };
            if ok == 0 { 0 } else { info.ActiveProcesses }
        }
    }

    impl Drop for Job {
        fn drop(&mut self) {
            // SAFETY: the handle is ours and closed only here, once.
            unsafe { CloseHandle(self.0) };
        }
    }

    /// Only reaches a console child that shares this process's console (open item: the GPUI app
    /// has none).
    pub(crate) fn break_console_group(pid: u32) {
        // SAFETY: takes plain integers; an unknown group id makes it fail, not misbehave.
        unsafe { GenerateConsoleCtrlEvent(CTRL_BREAK_EVENT, pid) };
    }
}
