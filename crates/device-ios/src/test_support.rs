//! `Tests/DeviceIOSTests/Support`: a process runner that replays canned output, a running process
//! that exits on cue, and the Swift suite's captured fixtures.

use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use async_trait::async_trait;
use crampet_primitives::error::Code;
use crampet_primitives::{CrampetError, SecretRedaction};
use crampet_processes::{
    ProcessCommand, ProcessOutput, ProcessRunning, RunningProcess, StreamingProcess,
};
use tokio::sync::watch;

/// What the fake runner answers a command with.
#[derive(Debug, Clone, Default)]
pub(crate) struct Reply {
    pub(crate) exit_code: i32,
    pub(crate) stdout: String,
    pub(crate) stderr: String,
}

impl Reply {
    pub(crate) fn stdout(stdout: impl Into<String>) -> Self {
        Self {
            stdout: stdout.into(),
            ..Self::default()
        }
    }

    pub(crate) fn failure(exit_code: i32, stderr: impl Into<String>) -> Self {
        Self {
            exit_code,
            stderr: stderr.into(),
            ..Self::default()
        }
    }
}

type Responder = dyn Fn(&ProcessCommand) -> Result<Reply, CrampetError> + Send + Sync;
type Starter = dyn Fn(&ProcessCommand, Option<&Path>) -> Result<Box<dyn RunningProcess>, CrampetError>
    + Send
    + Sync;

/// Replays canned output instead of running processes, and records every command. Clones share
/// the record, so a test keeps one while the code under test owns another.
#[derive(Clone)]
pub(crate) struct FakeProcessRunner {
    responder: Arc<Responder>,
    starter: Option<Arc<Starter>>,
    commands: Arc<Mutex<Vec<ProcessCommand>>>,
    redactions: Arc<Mutex<Vec<SecretRedaction>>>,
}

impl std::fmt::Debug for FakeProcessRunner {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("FakeProcessRunner").finish_non_exhaustive()
    }
}

impl Default for FakeProcessRunner {
    fn default() -> Self {
        Self::new(|_| Ok(Reply::default()))
    }
}

impl FakeProcessRunner {
    pub(crate) fn new(
        responder: impl Fn(&ProcessCommand) -> Result<Reply, CrampetError> + Send + Sync + 'static,
    ) -> Self {
        Self {
            responder: Arc::new(responder),
            starter: None,
            commands: Arc::default(),
            redactions: Arc::default(),
        }
    }

    /// Replies with what `reply` returns, never failing itself.
    pub(crate) fn replying(
        reply: impl Fn(&ProcessCommand) -> Reply + Send + Sync + 'static,
    ) -> Self {
        Self::new(move |command| Ok(reply(command)))
    }

    pub(crate) fn starting(
        starter: impl Fn(
            &ProcessCommand,
            Option<&Path>,
        ) -> Result<Box<dyn RunningProcess>, CrampetError>
        + Send
        + Sync
        + 'static,
    ) -> Self {
        Self {
            starter: Some(Arc::new(starter)),
            ..Self::default()
        }
    }

    pub(crate) fn commands(&self) -> Vec<ProcessCommand> {
        self.commands.lock().unwrap().clone()
    }

    /// What each `start` was asked to hide from its output.
    pub(crate) fn redactions(&self) -> Vec<SecretRedaction> {
        self.redactions.lock().unwrap().clone()
    }

    /// Arguments after `xcrun`, e.g. `["simctl", "boot", "…"]`.
    pub(crate) fn xcrun_arguments(&self) -> Vec<Vec<String>> {
        self.commands()
            .into_iter()
            .map(|command| command.arguments)
            .collect()
    }
}

#[async_trait]
impl ProcessRunning for FakeProcessRunner {
    async fn run(
        &self,
        command: &ProcessCommand,
        _timeout: Option<Duration>,
        check: bool,
    ) -> Result<ProcessOutput, CrampetError> {
        self.commands.lock().unwrap().push(command.clone());
        let reply = (self.responder)(command)?;
        let output = ProcessOutput {
            command: command.clone(),
            exit_code: reply.exit_code,
            stdout: reply.stdout.into_bytes(),
            stderr: reply.stderr.into_bytes(),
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
        self.commands.lock().unwrap().push(command.clone());
        self.redactions.lock().unwrap().push(redaction.clone());
        let Some(starter) = &self.starter else {
            return Err(CrampetError::new(Code::Unsupported, "no starter"));
        };
        starter(command, output)
    }

    fn start_streaming(
        &self,
        command: &ProcessCommand,
        _error_output: Option<&Path>,
    ) -> Result<Box<dyn StreamingProcess>, CrampetError> {
        self.commands.lock().unwrap().push(command.clone());
        Err(CrampetError::new(
            Code::Unsupported,
            "no streaming in this fake",
        ))
    }
}

/// When a fake process exits: finished once, with its code.
#[derive(Debug, Clone)]
pub(crate) struct ExitSignal(watch::Sender<Option<i32>>);

impl Default for ExitSignal {
    fn default() -> Self {
        Self(watch::Sender::new(None))
    }
}

impl ExitSignal {
    /// The first call wins.
    pub(crate) fn finish(&self, code: i32) {
        self.0.send_if_modified(|exit| {
            if exit.is_none() {
                *exit = Some(code);
                true
            } else {
                false
            }
        });
    }

    pub(crate) fn code(&self) -> Option<i32> {
        *self.0.borrow()
    }

    pub(crate) async fn wait(&self) -> i32 {
        let mut receiver = self.0.subscribe();
        let exit = receiver
            .wait_for(Option::is_some)
            .await
            .expect("the sender lives in self");
        exit.expect("waited for some")
    }
}

/// A `RunningProcess` that exits when its `exit` finishes, or with `128 + n` on signal `n`
/// (after `on_signal`).
pub(crate) struct FakeRunningProcess {
    pub(crate) exit: ExitSignal,
    on_signal: Box<dyn Fn(i32) + Send + Sync>,
}

impl std::fmt::Debug for FakeRunningProcess {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("FakeRunningProcess")
            .field("exit", &self.exit.code())
            .finish_non_exhaustive()
    }
}

pub(crate) const SIGINT: i32 = 2;
pub(crate) const SIGKILL: i32 = 9;
pub(crate) const SIGTERM: i32 = 15;

impl Default for FakeRunningProcess {
    fn default() -> Self {
        Self::new(ExitSignal::default(), |_| {})
    }
}

impl FakeRunningProcess {
    pub(crate) fn new(exit: ExitSignal, on_signal: impl Fn(i32) + Send + Sync + 'static) -> Self {
        Self {
            exit,
            on_signal: Box::new(on_signal),
        }
    }

    pub(crate) fn on_signal(on_signal: impl Fn(i32) + Send + Sync + 'static) -> Self {
        Self::new(ExitSignal::default(), on_signal)
    }

    fn signal(&self, number: i32) {
        if !self.is_running() {
            return;
        }
        (self.on_signal)(number);
        self.exit.finish(128 + number);
    }
}

#[async_trait]
impl RunningProcess for FakeRunningProcess {
    fn pid(&self) -> u32 {
        4242
    }

    fn is_running(&self) -> bool {
        self.exit.code().is_none()
    }

    fn interrupt(&self) {
        self.signal(SIGINT);
    }

    fn terminate(&self) {
        self.signal(SIGTERM);
    }

    fn kill(&self) {
        self.signal(SIGKILL);
    }

    async fn wait_for_exit(&self) -> i32 {
        self.exit.wait().await
    }
}

/// A file or folder in the temporary directory, removed when dropped.
#[derive(Debug)]
pub(crate) struct Temporary(pub(crate) PathBuf);

impl Temporary {
    pub(crate) fn path(prefix: &str) -> Self {
        Self(std::env::temp_dir().join(format!("{prefix}-{}", uuid::Uuid::new_v4())))
    }

    pub(crate) fn folder(prefix: &str) -> Self {
        let temporary = Self::path(prefix);
        std::fs::create_dir_all(&temporary.0).unwrap();
        temporary
    }
}

impl Drop for Temporary {
    fn drop(&mut self) {
        let _ = crate::files::remove_item(&self.0);
    }
}

/// Writes `contents` to `path` below `folder`, making the folders on the way.
pub(crate) fn write(folder: &Path, path: &str, contents: &str) {
    let file = folder.join(path);
    std::fs::create_dir_all(file.parent().unwrap()).unwrap();
    std::fs::write(file, contents).unwrap();
}

/// The argument after `flag`: `-derivedDataPath <path>` → `<path>`.
pub(crate) fn argument_after(command: &ProcessCommand, flag: &str) -> String {
    let index = command
        .arguments
        .iter()
        .position(|argument| argument == flag)
        .unwrap_or_else(|| panic!("no {flag} in {command}"));
    command.arguments[index + 1].clone()
}

/// The Swift suites' captured simctl output, read from `Support/SimctlFixtures.swift` so both
/// suites share one copy.
pub(crate) mod simctl_fixtures {
    use std::sync::OnceLock;

    pub(crate) const BOOTED_IPHONE_17: &str = "434520FE-6536-47E8-BAEF-84D1A8A00F6D";
    pub(crate) const IPHONE_17_ON_IOS_26: &str = "D67F0145-631B-4118-AFA0-5300AF417F51";

    /// `simctl list -j devicetypes devices`.
    pub(crate) fn devices() -> &'static str {
        static DEVICES: OnceLock<String> = OnceLock::new();
        DEVICES.get_or_init(|| super::swift_raw_literal("SimctlFixtures.swift", "devices"))
    }

    /// `simctl list -j runtimes`.
    pub(crate) fn runtimes() -> &'static str {
        static RUNTIMES: OnceLock<String> = OnceLock::new();
        RUNTIMES.get_or_init(|| super::swift_raw_literal("SimctlFixtures.swift", "runtimes"))
    }
}

/// `packages/core/Tests/DeviceIOSTests/<file>`.
pub(crate) fn swift_test_file(file: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../packages/core/Tests/DeviceIOSTests")
        .join(file)
}

/// The value of `static let <name> = #""" … """#` in a Swift support file, with the indentation
/// of its closing delimiter removed, as Swift does.
pub(crate) fn swift_raw_literal(file: &str, name: &str) -> String {
    let path = swift_test_file(&format!("Support/{file}"));
    let source = std::fs::read_to_string(&path)
        .unwrap_or_else(|error| panic!("{}: {error}", path.display()));
    let opening = format!("static let {name} = #\"\"\"\n");
    let start = source
        .find(&opening)
        .unwrap_or_else(|| panic!("no {name} in {file}"))
        + opening.len();
    let body = &source[start..];
    let end = body.find("\"\"\"#").expect("a closing delimiter");
    let (text, closing_line) = body[..end].rsplit_once('\n').expect("a multi-line literal");
    let indent = closing_line.len();
    text.lines()
        .map(|line| line.get(indent..).unwrap_or(line.trim_start()))
        .collect::<Vec<_>>()
        .join("\n")
}
