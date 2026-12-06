//! Running the binary under test, as `parity_run_case` does with `perl -e 'alarm 60; exec'`.

use std::fs::File;
use std::path::Path;
use std::process::{Command, ExitStatus, Stdio};
use std::time::{Duration, Instant};

/// The exit code a shell reports for a child that `alarm` stopped: 128 + SIGALRM.
pub const TIMED_OUT: i32 = 142;

/// What a run printed and how it ended.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Output {
    pub code: i32,
    pub stdout: Vec<u8>,
    pub stderr: Vec<u8>,
}

/// Runs `program` with `args` in `cwd`, stdin closed, stopping it after `timeout` with
/// [`TIMED_OUT`]. Output goes through files in `scratch`, as `lib.sh`'s does, so a grandchild that
/// keeps a pipe open can't hold the run up.
pub fn run(
    program: &Path,
    args: &[&str],
    cwd: &Path,
    scratch: &Path,
    timeout: Duration,
) -> std::io::Result<Output> {
    let out_path = scratch.join("stdout");
    let err_path = scratch.join("stderr");
    let mut child = Command::new(program)
        .args(args)
        .current_dir(cwd)
        .stdin(Stdio::null())
        .stdout(File::create(&out_path)?)
        .stderr(File::create(&err_path)?)
        .spawn()?;
    let start = Instant::now();
    let code = loop {
        if let Some(status) = child.try_wait()? {
            break code(status);
        }
        if start.elapsed() >= timeout {
            child.kill()?;
            child.wait()?;
            break TIMED_OUT;
        }
        std::thread::sleep(Duration::from_millis(5));
    };
    let output = Output {
        code,
        stdout: std::fs::read(&out_path)?,
        stderr: std::fs::read(&err_path)?,
    };
    std::fs::remove_file(out_path)?;
    std::fs::remove_file(err_path)?;
    Ok(output)
}

/// The code a shell's `$?` shows: 128 + the signal for a child a signal stopped.
fn code(status: ExitStatus) -> i32 {
    #[cfg(unix)]
    {
        use std::os::unix::process::ExitStatusExt;
        if let Some(signal) = status.signal() {
            return 128 + signal;
        }
    }
    status.code().unwrap_or(-1)
}

/// A new, empty folder in the system's temp folder, as `mktemp -d` makes one.
pub fn scratch_folder() -> std::io::Result<std::path::PathBuf> {
    use std::sync::atomic::{AtomicU64, Ordering};
    static NEXT: AtomicU64 = AtomicU64::new(0);
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |since| since.subsec_nanos());
    loop {
        let name = format!(
            "crampet-parity.{}.{}.{nanos}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        );
        let path = std::env::temp_dir().join(name);
        match std::fs::create_dir(&path) {
            Ok(()) => return Ok(path),
            Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => {}
            Err(error) => return Err(error),
        }
    }
}
