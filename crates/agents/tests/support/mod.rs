//! Fakes shared by the tests: a fake `claude`, a fake backend and stream-json lines.

#![allow(dead_code, reason = "each test binary uses its own part")]

pub mod stream_lines;

use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use async_trait::async_trait;
use crampet_agents::claude_code::{ClaudeCodeResult, Subtype, TerminalReason, Turn, Usage};
use crampet_agents::{AgentBackend, ClaudeCodeEvent, EventHandler};
use crampet_primitives::error::Code;
use crampet_primitives::{CrampetError, SecretRedaction};
use crampet_processes::{
    Lines, ProcessCommand, ProcessOutput, ProcessRunning, RunningProcess, StreamingProcess,
};
use tokio::sync::{mpsc, watch};

/// A directory removed on drop.
#[derive(Debug)]
pub struct TempDir(pub PathBuf);

impl TempDir {
    pub fn new(prefix: &str) -> Self {
        Self(std::env::temp_dir().join(format!("{prefix}-{}", uuid::Uuid::new_v4())))
    }

    pub fn join(&self, path: &str) -> PathBuf {
        self.0.join(path)
    }

    pub fn path(&self) -> &Path {
        &self.0
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

/// How a `FakeClaude` behaves.
#[derive(Debug, Clone, Default)]
pub struct Script {
    pub lines: Vec<String>,
    pub exit_code: i32,
    pub fails_to_start: bool,
    pub until_interrupted: bool,
    pub after_interrupt: Vec<String>,
    pub ignores_interrupt: bool,
    pub status: Option<String>,
    pub version: Option<String>,
    pub sign_in_exit_code: i32,
}

/// A `claude` that prints `lines`, then exits, or waits for a signal first. `run` answers
/// `--version` with `version` and anything else (`auth status`) with `status`.
#[derive(Debug, Clone)]
pub struct FakeClaude {
    script: Arc<Script>,
    state: Arc<Mutex<State>>,
}

#[derive(Debug, Default)]
struct State {
    command: Option<ProcessCommand>,
    commands: Vec<ProcessCommand>,
    signals: Vec<&'static str>,
}

impl FakeClaude {
    pub fn new(script: Script) -> Self {
        Self {
            script: Arc::new(script),
            state: Arc::default(),
        }
    }

    pub fn printing(lines: &[&str]) -> Self {
        Self::new(Script {
            lines: lines.iter().map(|&line| line.to_owned()).collect(),
            ..Script::default()
        })
    }

    pub fn command(&self) -> Option<ProcessCommand> {
        self.state.lock().unwrap().command.clone()
    }

    /// Every command `run` was given, in order.
    pub fn commands(&self) -> Vec<ProcessCommand> {
        self.state.lock().unwrap().commands.clone()
    }

    pub fn signals(&self) -> Vec<&'static str> {
        self.state.lock().unwrap().signals.clone()
    }
}

#[async_trait]
impl ProcessRunning for FakeClaude {
    async fn run(
        &self,
        command: &ProcessCommand,
        _timeout: Option<Duration>,
        _check: bool,
    ) -> Result<ProcessOutput, CrampetError> {
        {
            let mut state = self.state.lock().unwrap();
            state.command = Some(command.clone());
            state.commands.push(command.clone());
        }
        let output = |exit_code, stdout: &str, stderr: &str| ProcessOutput {
            command: command.clone(),
            exit_code,
            stdout: stdout.as_bytes().to_vec(),
            stderr: stderr.as_bytes().to_vec(),
        };
        let arguments = &command.arguments;
        if arguments.first().map(String::as_str) == Some("auth")
            && arguments.get(1).map(String::as_str) != Some("status")
        {
            let code = self.script.sign_in_exit_code;
            return Ok(output(
                code,
                "",
                if code == 0 { "" } else { "login failed" },
            ));
        }
        if arguments == &["--version"]
            && let Some(version) = &self.script.version
        {
            return Ok(output(0, version, ""));
        }
        match &self.script.status {
            Some(status) => Ok(output(0, status, "")),
            None => Err(CrampetError::new(
                Code::Unsupported,
                "FakeClaude has no auth status",
            )),
        }
    }

    fn start(
        &self,
        _command: &ProcessCommand,
        _output: Option<&Path>,
        _redaction: &SecretRedaction,
    ) -> Result<Box<dyn RunningProcess>, CrampetError> {
        Err(CrampetError::new(
            Code::Unsupported,
            "FakeClaude only streams",
        ))
    }

    fn start_streaming(
        &self,
        command: &ProcessCommand,
        _error_output: Option<&Path>,
    ) -> Result<Box<dyn StreamingProcess>, CrampetError> {
        self.state.lock().unwrap().command = Some(command.clone());
        if self.script.fails_to_start {
            return Err(CrampetError::new(
                Code::ProcessFailed,
                "`claude` failed: no such file",
            ));
        }
        let (sender, receiver) = mpsc::unbounded_channel();
        for line in &self.script.lines {
            sender.send(Ok(line.clone())).unwrap();
        }
        let (exit, _) = watch::channel(None);
        let process = FakeProcess {
            owner: self.clone(),
            sink: Mutex::new(Some(sender)),
            lines: Mutex::new(Some(Lines::new(receiver))),
            exit,
        };
        if !self.script.until_interrupted {
            process.finish(self.script.exit_code);
        }
        Ok(Box::new(process))
    }
}

#[derive(Debug)]
struct FakeProcess {
    owner: FakeClaude,
    sink: Mutex<Option<mpsc::UnboundedSender<Result<String, CrampetError>>>>,
    lines: Mutex<Option<Lines>>,
    exit: watch::Sender<Option<i32>>,
}

impl FakeProcess {
    fn finish(&self, code: i32) {
        self.sink.lock().unwrap().take();
        self.exit.send_replace(Some(code));
    }

    fn signal(&self, name: &'static str, number: i32) {
        if !self.is_running() {
            return;
        }
        self.owner.state.lock().unwrap().signals.push(name);
        if name == "SIGINT" && self.owner.script.ignores_interrupt {
            return;
        }
        if let Some(sink) = self.sink.lock().unwrap().as_ref() {
            for line in &self.owner.script.after_interrupt {
                let _ = sink.send(Ok(line.clone()));
            }
        }
        self.finish(128 + number);
    }
}

#[async_trait]
impl RunningProcess for FakeProcess {
    fn pid(&self) -> u32 {
        4242
    }

    fn is_running(&self) -> bool {
        self.exit.borrow().is_none()
    }

    fn interrupt(&self) {
        self.signal("SIGINT", 2);
    }

    fn terminate(&self) {
        self.signal("SIGTERM", 15);
    }

    fn kill(&self) {
        self.signal("SIGKILL", 9);
    }

    async fn wait_for_exit(&self) -> i32 {
        let mut exit = self.exit.subscribe();
        let code = *exit.wait_for(Option::is_some).await.unwrap();
        code.unwrap()
    }
}

impl StreamingProcess for FakeProcess {
    fn take_lines(&self) -> Option<Lines> {
        self.lines.lock().unwrap().take()
    }
}

/// A backend that answers every turn the same way and records the turns.
#[derive(Debug)]
pub struct FakeBackend {
    outcome: Result<ClaudeCodeResult, CrampetError>,
    events: Vec<ClaudeCodeEvent>,
    /// Never answers after its events, like a turn still running when it's dropped.
    pends: bool,
    recorded: Mutex<Vec<Turn>>,
}

impl FakeBackend {
    pub fn new(result: ClaudeCodeResult) -> Self {
        Self::with(Ok(result), Vec::new())
    }

    pub fn with(
        outcome: Result<ClaudeCodeResult, CrampetError>,
        events: Vec<ClaudeCodeEvent>,
    ) -> Self {
        Self {
            outcome,
            events,
            pends: false,
            recorded: Mutex::new(Vec::new()),
        }
    }

    pub fn failing(error: CrampetError) -> Self {
        Self::with(Err(error), Vec::new())
    }

    pub fn pending(events: Vec<ClaudeCodeEvent>) -> Self {
        Self {
            pends: true,
            ..Self::with(Ok(make(MakeResult::default())), events)
        }
    }

    /// A backend whose turn ends with `answer` as its structured output.
    pub fn answering(answer: &str) -> Self {
        Self::new(make(MakeResult {
            structured_output: Some(answer.as_bytes().to_vec()),
            ..MakeResult::default()
        }))
    }

    pub fn turns(&self) -> Vec<Turn> {
        self.recorded.lock().unwrap().clone()
    }
}

#[async_trait]
impl AgentBackend for FakeBackend {
    async fn run(&self, turn: Turn) -> Result<ClaudeCodeResult, CrampetError> {
        self.recorded.lock().unwrap().push(turn);
        if self.pends {
            std::future::pending::<()>().await;
        }
        self.outcome.clone()
    }

    async fn run_with_events(
        &self,
        turn: Turn,
        on_event: EventHandler,
    ) -> Result<ClaudeCodeResult, CrampetError> {
        self.recorded.lock().unwrap().push(turn);
        for event in &self.events {
            on_event(event.clone()).await;
        }
        if self.pends {
            std::future::pending::<()>().await;
        }
        self.outcome.clone()
    }
}

/// `ClaudeCodeResult.make`'s arguments.
#[derive(Debug, Clone)]
pub struct MakeResult {
    pub subtype: Subtype,
    pub is_error: bool,
    pub text: Option<String>,
    pub structured_output: Option<Vec<u8>>,
    pub cost_usd: f64,
    pub turns: i64,
}

impl Default for MakeResult {
    fn default() -> Self {
        Self {
            subtype: Subtype::SUCCESS,
            is_error: false,
            text: None,
            structured_output: None,
            cost_usd: 0.01,
            turns: 2,
        }
    }
}

pub fn make(result: MakeResult) -> ClaudeCodeResult {
    ClaudeCodeResult {
        session_id: "abc".to_owned(),
        subtype: Some(result.subtype),
        is_error: result.is_error,
        text: result.text,
        structured_output: result.structured_output,
        cost_usd: result.cost_usd,
        turns: result.turns,
        duration: Duration::from_secs(3),
        usage: Usage {
            input_tokens: 1,
            output_tokens: 1,
            cache_creation_input_tokens: 0,
            cache_read_input_tokens: 0,
        },
        terminal_reason: Some(TerminalReason::COMPLETED),
        permission_denials: 0,
    }
}
