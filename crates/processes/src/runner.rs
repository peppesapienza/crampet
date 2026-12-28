use std::ffi::OsStr;
use std::fs::{File, OpenOptions};
use std::io::Read;
use std::path::Path;
use std::process::Stdio;
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;

use async_trait::async_trait;
use crampet_primitives::error::Code;
use crampet_primitives::{CrampetError, SECRET_PREFIX, SecretRedaction};
use tokio::io::{AsyncRead, AsyncReadExt};
use tokio::process::{Child, Command};
use tokio::sync::{mpsc, oneshot, watch};
use tokio::time::Instant;

use crate::child::{TreeChild, killed, tree_gone};
use crate::command::{ProcessCommand, ProcessOutput};
use crate::redacting_log::OutputLog;
use crate::running::{Lines, ProcessRunning, RunningProcess, StreamingProcess};
use crate::tree::{ProcessTree, Stop, exit_code};

/// `ProcessRunning` on `tokio::process`. A timeout or dropping `run`'s future stops the child's
/// whole tree: SIGTERM, then SIGKILL after `kill_grace_period`. Shutting the runtime down kills
/// every tree still running. Captured output is bounded by `output_limit`.
#[derive(Debug, Clone)]
pub struct ProcessRunner {
    /// How long a tree gets to exit after SIGTERM (on timeout or cancellation) before SIGKILL.
    pub kill_grace_period: Duration,
    /// The most stdout (and, separately, stderr) bytes `run` captures before failing, and the
    /// longest line `start_streaming` reads.
    pub output_limit: usize,
}

impl Default for ProcessRunner {
    fn default() -> Self {
        Self {
            kill_grace_period: Duration::from_secs(5),
            output_limit: 64 << 20,
        }
    }
}

/// Starts `command` as a process that outlives this one and that no one here waits for or stops:
/// in a session of its own, without this process's standard streams. Its stderr goes to `errors`
/// (created or appended to: another one may be writing there). Needs a Tokio runtime, which reaps it if it ends first.
pub fn start_detached(command: &ProcessCommand, errors: &Path) -> Result<(), CrampetError> {
    let command = ProcessCommand {
        detaches_from_terminal: true,
        ..command.clone()
    };
    let errors = open(errors, OpenOptions::new().create(true).append(true))?;
    spawn(&command, Stdio::null(), Stdio::from(errors))?;
    command.log_started("detached");
    Ok(())
}

type Captured = Result<(Vec<u8>, Vec<u8>), CrampetError>;

#[async_trait]
impl ProcessRunning for ProcessRunner {
    /// A dropped future stops the tree in the background: SIGTERM now, SIGKILL after the grace.
    async fn run(
        &self,
        command: &ProcessCommand,
        timeout: Option<Duration>,
        check: bool,
    ) -> Result<ProcessOutput, CrampetError> {
        let started = Instant::now();
        let mut child = spawn(command, Stdio::piped(), Stdio::piped())?;
        command.log_started("run");
        let tree = Arc::new(adopt(command, &child)?);
        let (exit_tx, exit) = watch::channel(None);
        let (captured_tx, captured) = oneshot::channel::<Captured>();
        let (stdout, stderr) = (child.stdout.take(), child.stderr.take());
        let (limit, described) = (self.output_limit, command.to_string());
        // Owns the child until it's reaped, so it outlives a dropped `run` and its teardown.
        let owned = KillOnDrop(Some(tree.clone()));
        tokio::spawn(async move {
            let (out, err, status) = tokio::join!(
                read_bounded(stdout, limit, &described),
                read_bounded(stderr, limit, &described),
                child.wait()
            );
            let _ = exit_tx.send(Some(status.map_or(-1, exit_code)));
            let _ = captured_tx.send(out.and_then(|out| Ok((out, err?))));
            owned.disarm();
        });

        let mut teardown = Teardown::new(tree, exit, self.kill_grace_period);
        let finished = match timeout {
            Some(timeout) => tokio::time::timeout(timeout, captured).await.ok(),
            None => Some(captured.await),
        };
        let Some(finished) = finished else {
            teardown.stop().await;
            tracing::debug!(
                program = %command.program(),
                timed_out = true,
                elapsed_ms = elapsed_ms(started),
                "process ended"
            );
            // `{:?}` writes `30.0` and `0.3`, as Swift's `Duration` does.
            let seconds = timeout.unwrap_or_default().as_secs_f64();
            return Err(CrampetError::new(
                Code::Timeout,
                format!("`{command}` timed out after {seconds:?} seconds"),
            ));
        };
        let (stdout, stderr) = match finished {
            Ok(Ok(captured)) => captured,
            Ok(Err(error)) => {
                teardown.stop().await;
                return Err(error);
            }
            Err(_) => return Err(CrampetError::new(Code::Internal, "lost the child")),
        };
        let exit_code = teardown.exit_code();
        teardown.disarm();
        tracing::debug!(
            program = %command.program(),
            exit_code,
            elapsed_ms = elapsed_ms(started),
            "process ended"
        );
        let output = ProcessOutput {
            command: command.clone(),
            exit_code,
            stdout,
            stderr,
        };
        if check && !output.succeeded() {
            return Err(output.failure());
        }
        Ok(output)
    }

    fn start(
        &self,
        command: &ProcessCommand,
        output: Option<&Path>,
        redaction: &SecretRedaction,
    ) -> Result<Box<dyn RunningProcess>, CrampetError> {
        let log = output
            .map(create)
            .transpose()?
            .map(|file| Arc::new(Mutex::new(OutputLog::new(file, redaction.clone()))));
        // stdout and stderr share one pipe, so the log keeps their order (`.combinedWithOutput`).
        let (reader, stdout, stderr) = match &log {
            Some(_) => {
                let (reader, writer) = std::io::pipe().map_err(|error| internal(error))?;
                let stderr = writer.try_clone().map_err(|error| internal(error))?;
                (Some(reader), Stdio::from(writer), Stdio::from(stderr))
            }
            None => (None, Stdio::null(), Stdio::null()),
        };
        let started = Instant::now();
        let mut child = spawn(command, stdout, stderr)?;
        command.log_started("start");
        let tree = Arc::new(adopt(command, &child)?);
        let pid = child.id().unwrap_or_default();
        let (exit_tx, exit) = watch::channel(None);
        let program = command.program();
        let copied = log.clone();
        let copying = tokio::task::spawn_blocking(move || {
            if let (Some(reader), Some(log)) = (reader, copied) {
                copy_output(reader, &log);
            }
        });
        // Owns the child for its whole life, as Swift's `Task` in `SubprocessChild.launch`.
        let owned = KillOnDrop(Some(tree.clone()));
        tokio::spawn(async move {
            let (status, _) = tokio::join!(child.wait(), copying);
            let code = status.map_or(-1, exit_code);
            tracing::debug!(%program, exit_code = code, elapsed_ms = elapsed_ms(started), "process ended");
            let _ = exit_tx.send(Some(code));
            owned.disarm();
        });
        Ok(Box::new(
            TreeChild::new(pid, tree, exit, None).logging_to(log),
        ))
    }

    /// A line longer than `output_limit` fails `lines` and stops the tree with SIGTERM: nothing
    /// would drain stdout any more, so the child would block on a full pipe.
    fn start_streaming(
        &self,
        command: &ProcessCommand,
        error_output: Option<&Path>,
    ) -> Result<Box<dyn StreamingProcess>, CrampetError> {
        let stderr = match error_output {
            Some(path) => Stdio::from(create(path)?),
            None => Stdio::null(),
        };
        let started = Instant::now();
        let mut child = spawn(command, Stdio::piped(), stderr)?;
        command.log_started("streaming");
        let tree = Arc::new(adopt(command, &child)?);
        let pid = child.id().unwrap_or_default();
        let (exit_tx, exit) = watch::channel(None);
        let program = command.program();
        let (sink, lines) = mpsc::unbounded_channel();
        let stdout = child.stdout.take().expect("piped");
        let (limit, described, reading_tree) =
            (self.output_limit, command.to_string(), tree.clone());
        // Owns the child for its whole life; the exit is reported once stdout is drained.
        let owned = KillOnDrop(Some(tree.clone()));
        tokio::spawn(async move {
            let reading = read_lines(stdout, limit, &sink, &reading_tree, &described);
            let (status, ()) = tokio::join!(child.wait(), reading);
            let code = status.map_or(-1, exit_code);
            tracing::debug!(%program, exit_code = code, elapsed_ms = elapsed_ms(started), "process ended");
            let _ = exit_tx.send(Some(code));
            owned.disarm();
        });
        Ok(Box::new(TreeChild::new(
            pid,
            tree,
            exit,
            Some(Lines::new(lines)),
        )))
    }
}

/// Stops a `run`'s tree when it times out, or when the future is dropped mid-run.
struct Teardown {
    tree: Arc<ProcessTree>,
    exit: watch::Receiver<Option<i32>>,
    grace: Duration,
    armed: bool,
}

impl Teardown {
    fn new(tree: Arc<ProcessTree>, exit: watch::Receiver<Option<i32>>, grace: Duration) -> Self {
        Self {
            tree,
            exit,
            grace,
            armed: true,
        }
    }

    fn exit_code(&self) -> i32 {
        self.exit.borrow().unwrap_or(-1)
    }

    fn disarm(mut self) {
        self.armed = false;
    }

    async fn stop(&mut self) {
        stop_tree(&self.tree, self.exit.clone(), self.grace).await;
        self.armed = false;
    }
}

impl Drop for Teardown {
    fn drop(&mut self) {
        if !self.armed {
            return;
        }
        let (tree, exit, grace) = (self.tree.clone(), self.exit.clone(), self.grace);
        if let Ok(runtime) = tokio::runtime::Handle::try_current() {
            // `drop` can't wait out the grace period; the task can. If the runtime shuts down
            // first, `KillOnDrop` kills the tree rather than leave it running.
            let guard = KillOnDrop(Some(tree.clone()));
            runtime.spawn(async move {
                stop_tree(&tree, exit, grace).await;
                guard.disarm();
            });
        } else {
            tree.signal(Stop::Kill);
        }
    }
}

/// Kills the tree if dropped armed. Each task that owns a child holds one, made before the task
/// is spawned: a runtime that shuts down drops its tasks, some never polled, and on Unix nothing
/// else would stop their children.
struct KillOnDrop(Option<Arc<ProcessTree>>);

impl KillOnDrop {
    fn disarm(mut self) {
        self.0 = None;
    }
}

impl Drop for KillOnDrop {
    fn drop(&mut self) {
        if let Some(tree) = &self.0 {
            tree.signal(Stop::Kill);
        }
    }
}

/// SIGTERM to the tree, then SIGKILL after `grace` (swift-subprocess' `gracefulShutDown`).
async fn stop_tree(tree: &ProcessTree, exit: watch::Receiver<Option<i32>>, grace: Duration) {
    tree.signal(Stop::Terminate);
    if tree_gone(tree, exit.clone(), Instant::now() + grace).await {
        return;
    }
    tree.signal(Stop::Kill);
    killed(tree, exit).await;
}

fn elapsed_ms(since: Instant) -> u64 {
    u64::try_from(since.elapsed().as_millis()).unwrap_or(u64::MAX)
}

/// As the OS matches a variable's name (D78): Windows ignores its case.
fn is_secret(name: &OsStr) -> bool {
    let (name, prefix) = (name.as_encoded_bytes(), SECRET_PREFIX.as_bytes());
    if cfg!(windows) {
        let start = name.get(..prefix.len());
        start.is_some_and(|start| start.eq_ignore_ascii_case(prefix))
    } else {
        name.starts_with(prefix)
    }
}

fn spawn(command: &ProcessCommand, stdout: Stdio, stderr: Stdio) -> Result<Child, CrampetError> {
    let mut process = Command::new(&command.executable);
    process
        .args(&command.arguments)
        .stdin(Stdio::null())
        .stdout(stdout)
        .stderr(stderr);
    if !command.inherits_environment {
        process.env_clear();
    }
    for (name, _) in std::env::vars_os() {
        if is_secret(&name) {
            process.env_remove(name);
        }
    }
    for name in command.withheld_variables {
        process.env_remove(name);
    }
    process.envs(&command.environment);
    if let Some(directory) = &command.current_directory {
        process.current_dir(directory);
    }
    ProcessTree::prepare(&mut process, command.detaches_from_terminal);
    process
        .spawn()
        .map_err(|e| CrampetError::new(Code::ProcessFailed, format!("`{command}` failed: {e}")))
}

fn adopt(command: &ProcessCommand, child: &Child) -> Result<ProcessTree, CrampetError> {
    ProcessTree::adopt(child).map_err(|e| {
        CrampetError::new(
            Code::ProcessFailed,
            format!("Can't track `{command}`'s processes: {e}"),
        )
    })
}

pub(crate) fn create(path: &Path) -> Result<File, CrampetError> {
    open(
        path,
        OpenOptions::new().create(true).write(true).truncate(true),
    )
}

#[track_caller]
fn open(path: &Path, options: &OpenOptions) -> Result<File, CrampetError> {
    options.open(path).map_err(|e| {
        CrampetError::new(
            Code::ProcessFailed,
            format!("Can't create output file {}: {e}", path.display()),
        )
    })
}

#[track_caller]
fn internal(error: std::io::Error) -> CrampetError {
    CrampetError::new(Code::Internal, error.to_string()).with_source(error)
}

/// Reads all of `reader`, failing once it's over `limit` bytes.
async fn read_bounded(
    reader: Option<impl AsyncRead + Unpin>,
    limit: usize,
    command: &str,
) -> Result<Vec<u8>, CrampetError> {
    let Some(reader) = reader else {
        return Ok(Vec::new());
    };
    let mut bytes = Vec::new();
    let limit_plus_one = u64::try_from(limit).unwrap_or(u64::MAX).saturating_add(1);
    reader
        .take(limit_plus_one)
        .read_to_end(&mut bytes)
        .await
        .map_err(|e| CrampetError::new(Code::ProcessFailed, format!("`{command}` failed: {e}")))?;
    if bytes.len() > limit {
        return Err(CrampetError::new(
            Code::ProcessFailed,
            format!("`{command}` failed: its output is over {limit} bytes"),
        ));
    }
    Ok(bytes)
}

/// Splits `stdout` on LF into `sink`; a line over `limit` fails it and stops the tree.
async fn read_lines(
    mut stdout: impl AsyncRead + Unpin,
    limit: usize,
    sink: &mpsc::UnboundedSender<Result<String, CrampetError>>,
    tree: &ProcessTree,
    command: &str,
) {
    let mut pending = Vec::new();
    let mut chunk = vec![0u8; 64 << 10];
    loop {
        let read = match stdout.read(&mut chunk).await {
            Ok(0) => break,
            Ok(read) => read,
            Err(error) => {
                let _ = sink.send(Err(CrampetError::new(
                    Code::ProcessFailed,
                    format!("Can't read the output of `{command}`: {error}"),
                )));
                return;
            }
        };
        pending.extend_from_slice(&chunk[..read]);
        let mut start = 0;
        while let Some(end) = pending[start..].iter().position(|&b| b == b'\n') {
            let line = &pending[start..start + end];
            if line.len() > limit {
                break;
            }
            let _ = sink.send(Ok(String::from_utf8_lossy(line).into_owned()));
            start += end + 1;
        }
        pending.drain(..start);
        if pending.len() > limit {
            let _ = sink.send(Err(CrampetError::new(
                Code::ProcessFailed,
                format!("Can't read the output of `{command}`: a line is over {limit} bytes"),
            )));
            tree.signal(Stop::Terminate);
            return;
        }
    }
    if !pending.is_empty() {
        let _ = sink.send(Ok(String::from_utf8_lossy(&pending).into_owned()));
    }
}

/// Copies a child's output to its log until it ends. Blocking: `PipeReader`.
fn copy_output(mut reader: impl Read, log: &Mutex<OutputLog>) {
    let mut chunk = vec![0u8; 64 << 10];
    loop {
        let read = match reader.read(&mut chunk) {
            Ok(0) | Err(_) => break,
            Ok(read) => read,
        };
        log.lock()
            .unwrap_or_else(PoisonError::into_inner)
            .write(&chunk[..read]);
    }
    log.lock().unwrap_or_else(PoisonError::into_inner).finish();
}
