//! What `crampet run` prints as a run session goes, and its exit code: lines for each event over
//! `RunProgress`, the fold the app shows too (D51), so it says only what the log says.

use std::future::Future;
use std::time::Duration;

use crampet_device::AppState;
use crampet_engine::progress::{ProgressFlow, RunProgress, Verdict};
use crampet_engine::session_event::{FlowRecord, LogLevel, StepRecord};
use crampet_engine::session_event::{SessionEntry, SessionEvent, SessionState};
use crampet_engine::{EventStream, JunitReport, RunHandle, RunOutcome, SessionFiles};

use crampet_execution::{RunResultStatus, StepStatus, StepWarning};
use crampet_flows::Restriction;
use crampet_primitives::{CrampetError, FlowId, Keyword, Listed};

use crate::commands::shown_folder;
use crate::output::Shown;

/// Where a report reads a session's entries from: `Engine::events`, or a test's list.
pub trait EntrySource: Send {
    fn next_entry(
        &mut self,
    ) -> impl Future<Output = Option<Result<SessionEntry, CrampetError>>> + Send;
}

impl EntrySource for EventStream {
    async fn next_entry(&mut self) -> Option<Result<SessionEntry, CrampetError>> {
        self.next().await
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct RunReport {
    folder: SessionFiles,
    progress: RunProgress,
}

impl RunReport {
    pub fn new(folder: SessionFiles) -> Self {
        Self {
            folder,
            progress: RunProgress::new(),
        }
    }

    /// `Running 3 flows: a, b and c`, printed before the session's events are read.
    pub fn header(handle: &RunHandle) -> String {
        let flows: Vec<&str> = handle.flows.iter().map(FlowId::as_str).collect();
        format!(
            "Running {} flow{}: {}",
            flows.len(),
            if flows.len() == 1 { "" } else { "s" },
            flows.listed()
        )
    }

    /// Records `entries` to their end, printing each one's lines; returns the report and why the
    /// stream ended early, if it did.
    pub async fn following(
        mut self,
        mut entries: impl EntrySource,
    ) -> (Self, Option<CrampetError>) {
        while let Some(entry) = entries.next_entry().await {
            match entry {
                Ok(entry) => {
                    for line in self.record(&entry) {
                        println!("{line}");
                    }
                }
                Err(error) => return (self, Some(error)),
            }
        }
        (self, None)
    }

    /// Why the session ended `error`.
    pub fn error(&self) -> Option<&CrampetError> {
        self.progress.error.as_ref()
    }

    pub fn results(&self) -> Vec<FlowRecord> {
        self.progress.results()
    }

    pub fn progress(&self) -> &RunProgress {
        &self.progress
    }

    /// Takes in the session's next entry and returns the lines that show it.
    pub fn record(&mut self, entry: &SessionEntry) -> Vec<String> {
        self.progress.apply(entry);
        match &entry.event {
            SessionEvent::StateChanged { state, .. } => match state {
                SessionState::Building => vec!["Building the app and the driver…".to_owned()],
                SessionState::PreparingDevice => vec!["Preparing the simulator…".to_owned()],
                _ => Vec::new(),
            },
            SessionEvent::RunStarted { setup, .. } => {
                let app = setup.build.as_deref().map_or_default(|build| {
                    format!(", app {}", build.chars().take(12).collect::<String>())
                });
                let mut lines = vec![format!(
                    "Running on {}, {} {}, {}{app}",
                    setup.device_name, setup.os_name, setup.os_version, setup.locale
                )];
                if !setup.services_off.is_empty() {
                    let off: Vec<&str> = setup.services_off.iter().map(|s| s.as_str()).collect();
                    lines.push(format!("Without {}", off.join(", ")));
                }
                lines
            }
            SessionEvent::RunFlowStarted { flow_id } => {
                let title = match self.progress.flows.last() {
                    Some(flow) if flow.attempt > 1 => {
                        format!("{flow_id} (attempt {})", flow.attempt)
                    }
                    _ => flow_id.to_string(),
                };
                vec![String::new(), title]
            }
            SessionEvent::RunStepResult { step } => {
                let intent = self
                    .progress
                    .flows
                    .last()
                    .and_then(|flow| flow.intent(&step.path));
                step_lines(step, intent)
            }
            SessionEvent::RunFlowFinished { result } => flow_lines(result),
            SessionEvent::Log { level, message } => printed(*level, message),
            // The header named the flows; the summary names those skipped and not run. An
            // authoring session's events aren't a run's.
            _ => Vec::new(),
        }
    }

    /// How the run ended: the counts, then each flow that didn't pass with its evidence, those
    /// skipped and those it didn't get to, and the session's folder.
    pub fn summary(&self) -> String {
        let mut didnt_pass: Vec<(ProgressFlow, FlowRecord)> = Vec::new();
        let mut stopped: Vec<ProgressFlow> = Vec::new();
        let mut skipped: Vec<Restriction> = Vec::new();
        let mut not_run: Vec<FlowId> = Vec::new();
        let mut passed = 0;
        for verdict in self.progress.verdicts() {
            match verdict {
                Verdict::Finished(_, result) if result.status == RunResultStatus::Passed => {
                    passed += 1;
                }
                Verdict::Finished(flow, result) => didnt_pass.push((flow, result)),
                Verdict::Stopped(flow) => stopped.push(flow),
                Verdict::Skipped(restriction) => skipped.push(restriction),
                Verdict::NotRun(id) => not_run.push(id),
            }
        }
        let count = |status| {
            didnt_pass
                .iter()
                .filter(|(_, result)| result.status == status)
                .count()
        };
        let counts: Vec<String> = [
            (passed, "passed"),
            (count(RunResultStatus::Failed), "failed"),
            (count(RunResultStatus::Error), "errored"),
            (count(RunResultStatus::Flaky), "flaky"),
            (stopped.len(), "stopped"),
            (skipped.len(), "skipped"),
            (not_run.len(), "not run"),
        ]
        .into_iter()
        .filter(|(count, _)| *count > 0)
        .map(|(count, what)| format!("{count} {what}"))
        .collect();
        let ending = match self.progress.state {
            Some(SessionState::Completed) => "Completed",
            Some(SessionState::Cancelled) => "Cancelled",
            Some(SessionState::Error) => "Stopped by an error",
            Some(SessionState::Abandoned) => "Abandoned",
            _ => "Ended early",
        };
        let duration = self
            .progress
            .duration()
            .map_or_default(|duration| format!(" in {}", duration.shown()));
        let counted = if counts.is_empty() {
            "nothing ran".to_owned()
        } else {
            counts.join(", ")
        };
        let mut lines = vec![String::new(), format!("{ending}{duration}: {counted}")];
        for (flow, result) in &didnt_pass {
            lines.push(String::new());
            if result.status == RunResultStatus::Flaky {
                lines.push(format!(
                    "! {} flaky: passed on attempt {}",
                    flow.id, flow.attempt
                ));
                for attempt in &flow.earlier {
                    if let Some(failed) = &attempt.result {
                        lines.extend(self.attempt_summary(attempt, failed));
                    }
                }
            } else {
                lines.extend(self.attempt_summary(flow, result));
            }
        }
        for flow in &stopped {
            let step = flow
                .steps
                .last()
                .map_or_default(|step| format!(" at {}: {}", step.path, step.intent));
            lines.push(String::new());
            lines.push(format!("- {} stopped{step}, before it finished", flow.id));
        }
        if !skipped.is_empty() {
            lines.push(String::new());
            lines.push("Skipped:".to_owned());
            lines.extend(
                skipped
                    .iter()
                    .map(|restriction| format!("  {}: {restriction}", restriction.flow)),
            );
        }
        if !not_run.is_empty() {
            lines.push(String::new());
            lines.push("Not run:".to_owned());
            lines.extend(not_run.iter().map(|id| format!("  {id}")));
        }
        lines.push(String::new());
        lines.push(format!("Session: {}", shown_folder(&self.folder.path)));
        lines.join("\n")
    }

    fn attempt_summary(&self, flow: &ProgressFlow, result: &FlowRecord) -> Vec<String> {
        let intent = result
            .stopped_at
            .as_ref()
            .and_then(|path| flow.intent(path));
        flow_summary(result, intent, &flow.evidence_in(&self.folder))
    }

    pub fn outcome(&self) -> RunOutcome {
        self.progress.outcome()
    }

    /// 130 when cancelled, as a shell reports an interrupt; 1 when a flow failed; 2 when the run
    /// or a flow couldn't go on; 0 when every flow it ran passed.
    pub fn exit_code(&self) -> u8 {
        match self.outcome() {
            RunOutcome::Passed => 0,
            RunOutcome::Failed => 1,
            RunOutcome::Error => 2,
            RunOutcome::Cancelled => 130,
        }
    }

    /// The `JUnit` XML of the run so far (`--junit`), from the same verdicts as the summary.
    pub fn junit(&self) -> JunitReport {
        JunitReport::new(self.progress.clone(), self.folder.clone())
    }
}

/// `✓ s1  Open the sign-in screen (0.4 s)`, then its warnings or error, indented.
fn step_lines(step: &StepRecord, intent: Option<&str>) -> Vec<String> {
    let mark = match step.status {
        StepStatus::Passed => "✓",
        StepStatus::Failed => "✗",
        StepStatus::Skipped => "-",
    };
    let duration = milliseconds(step.duration_ms).shown();
    let mut lines = vec![format!(
        "  {mark} {}  {} ({duration})",
        step.path,
        intent.unwrap_or_default()
    )];
    lines.extend(
        step.warnings
            .iter()
            .map(|warning| format!("      warning: {}", warning_shown(warning))),
    );
    if let Some(error) = &step.error {
        lines.push(format!("      {}", error.line()));
    }
    lines
}

/// `✗ auth.sign-in failed at s5 in 12.0 s`; the error too when it couldn't go on, as no step
/// showed it.
fn flow_lines(result: &FlowRecord) -> Vec<String> {
    let mark = match result.status {
        RunResultStatus::Passed => "✓",
        RunResultStatus::Flaky => "!",
        RunResultStatus::Failed | RunResultStatus::Error => "✗",
    };
    let at = result
        .stopped_at
        .as_ref()
        .map_or_default(|path| format!(" at {path}"));
    let line = format!(
        "{mark} {} {}{at} in {}",
        result.flow_id,
        outcome(result.status),
        milliseconds(result.duration_ms).shown()
    );
    match (&result.error, result.status) {
        (Some(error), RunResultStatus::Error) => vec![line, format!("  {}", error.line())],
        _ => vec![line],
    }
}

/// `✗ auth.sign-in failed at s5: Home greets the signed-in user`, then why and the evidence.
fn flow_summary(result: &FlowRecord, intent: Option<&str>, evidence: &[String]) -> Vec<String> {
    let step = result.stopped_at.as_ref().map_or_default(|path| {
        let intent = intent.map_or_default(|intent| format!(": {intent}"));
        format!(" at {path}{intent}")
    });
    let mut lines = vec![format!(
        "✗ {} {}{step}",
        result.flow_id,
        outcome(result.status)
    )];
    if let Some(error) = &result.error {
        lines.extend(error.lines().into_iter().map(|line| format!("  {line}")));
    }
    if let Some(state) = result.app_state
        && state != AppState::Foreground
    {
        lines.push(format!("  app: {}", app_state(state)));
    }
    for (index, path) in evidence.iter().enumerate() {
        let label = if index == 0 {
            "  evidence  "
        } else {
            "            "
        };
        lines.push(format!("{label}{path}"));
    }
    lines
}

fn outcome(status: RunResultStatus) -> &'static str {
    match status {
        RunResultStatus::Passed => "passed",
        RunResultStatus::Failed => "failed",
        RunResultStatus::Error => "couldn't go on",
        RunResultStatus::Flaky => "flaky",
    }
}

fn app_state(state: AppState) -> &'static str {
    match state {
        AppState::NotRunning => "notRunning",
        AppState::Background => "background",
        AppState::Foreground => "foreground",
        AppState::Unknown => "unknown",
    }
}

fn warning_shown(warning: &StepWarning) -> String {
    match warning {
        StepWarning::SelectorDrift { fallback } => {
            format!("the selector didn't match; fallback {} did", fallback + 1)
        }
        StepWarning::NoEffect => "nothing on screen changed".to_owned(),
        StepWarning::Interruption { alert, pressed } => {
            let title = alert
                .title
                .as_deref()
                .or(alert.message.as_deref())
                .unwrap_or("a system prompt");
            format!("answered “{title}” with {pressed}")
        }
    }
}

/// A `log` entry as `crampet` prints it: only warnings and errors print; the log keeps every
/// line.
pub fn printed(level: LogLevel, message: &str) -> Vec<String> {
    match level {
        LogLevel::Warning => vec![format!("warning: {message}")],
        LogLevel::Error => vec![format!("error: {message}")],
        _ => Vec::new(),
    }
}

/// A record's milliseconds; a negative one, which no run writes, shows as none.
fn milliseconds(ms: i64) -> Duration {
    Duration::from_millis(u64::try_from(ms).unwrap_or_default())
}
