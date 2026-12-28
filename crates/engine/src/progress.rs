use std::collections::{HashMap, HashSet};
use std::time::{Duration, SystemTime};

use crampet_execution::{EvidenceKind, RunResultStatus, RunSetup, StepPath, evidence_folder};
use crampet_flows::Restriction;
use crampet_primitives::{CrampetError, FlowId, RunId};

use crate::outcome::RunOutcome;
use crate::request::SessionFiles;
use crate::session_event::{
    FlowRecord, LogLevel, SessionEntry, SessionEvent, SessionState, StepRecord,
};

/// A run session's events folded into where the run is: what `crampet run` prints and the app's
/// Runs screen show (D51). One fold for both, so the two can't drift; it's pure, so a log gives
/// the same progress live, replayed or after a relaunch.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct RunProgress {
    /// `None` before the first entry.
    pub state: Option<SessionState>,
    /// Why the session is `error`.
    pub error: Option<CrampetError>,
    /// The flows the run selected, in order (`runSelected`); `None` for a log written before
    /// that event, whose selection is the flows that started.
    pub selected: Option<Vec<FlowId>>,
    /// The flows the selection left out for the run's environment (D41).
    pub skipped: Vec<Restriction>,
    /// Set once the device is ready (`runStarted`): a session whose build fails has none.
    pub run: Option<Started>,
    /// The flows the run has started, in order.
    pub flows: Vec<ProgressFlow>,
    /// Evidence written outside any flow (the driver's log), as paths under `artifacts/`.
    pub artifacts: Vec<String>,
    pub log: Vec<LogLine>,
    /// The time of the first and, once the session is over, the terminal entry.
    pub started_at: Option<SystemTime>,
    pub ended_at: Option<SystemTime>,
    /// The number of the last entry applied (0 for none): a follower resumes from the next.
    pub last_seq: u64,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Started {
    pub id: RunId,
    pub setup: RunSetup,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LogLine {
    pub at: SystemTime,
    pub level: LogLevel,
    pub message: String,
}

/// A flow of the run and how far it got. A `runFlow` step's called flow isn't a flow of its own:
/// its steps are in `steps` of the flow that called it, with their own `flow_id`. A retried flow
/// is one flow: its latest attempt, with those before it in `earlier` (D85).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProgressFlow {
    pub id: FlowId,
    /// Which attempt this is, from 1.
    pub attempt: u32,
    /// The attempts before this one, oldest first: each failed.
    pub earlier: Vec<ProgressFlow>,
    pub steps: Vec<ProgressStep>,
    /// Its evidence (D30), as paths under `artifacts/`.
    pub artifacts: Vec<String>,
    /// `None` while the flow runs.
    pub result: Option<FlowRecord>,
    /// Set when the session ended with the flow unfinished: cancelled, errored or abandoned.
    pub is_stopped: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProgressStep {
    pub path: StepPath,
    /// The flow the step belongs to, which isn't the progress's when it's a called flow's.
    pub flow_id: FlowId,
    pub intent: String,
    /// `None` while the step runs.
    pub result: Option<StepRecord>,
    /// Set when the session ended with the step unfinished.
    pub is_stopped: bool,
}

impl ProgressFlow {
    fn new(id: FlowId) -> Self {
        Self {
            id,
            attempt: 1,
            earlier: Vec::new(),
            steps: Vec::new(),
            artifacts: Vec::new(),
            result: None,
            is_stopped: false,
        }
    }

    pub fn is_running(&self) -> bool {
        self.result.is_none()
    }

    /// The attempt the run's verdict is about: the latest, unless it couldn't get to a verdict
    /// (cancelled, or the run couldn't go on) and one before it failed, which stands.
    pub fn decisive(&self) -> &ProgressFlow {
        let is_without_verdict = self.is_stopped
            || self
                .result
                .as_ref()
                .is_some_and(|result| result.status == RunResultStatus::Error);
        match self.earlier.last() {
            Some(failed) if is_without_verdict => failed,
            _ => self,
        }
    }

    /// The attempt numbered `attempt`, the latest or an earlier one.
    pub fn attempt(&self, attempt: u32) -> Option<&ProgressFlow> {
        std::iter::once(self)
            .chain(&self.earlier)
            .find(|flow| flow.attempt == attempt)
    }

    /// Running now, which a flow stopped by the session's end isn't.
    pub fn is_live(&self) -> bool {
        self.is_running() && !self.is_stopped
    }

    /// The intent of the last step started at `path`: paths are unique within a flow, called
    /// flows' steps included (`s2/s1`).
    pub fn intent(&self, path: &StepPath) -> Option<&str> {
        self.steps
            .iter()
            .rev()
            .find(|step| &step.path == path)
            .map(|step| step.intent.as_str())
    }

    /// The evidence to look at first, as paths under `artifacts/`: the files left where the flow
    /// stopped (the screen, the snapshot, the crash report, D30), then its folder, ending in
    /// `/`, when its steps left files of their own. What `crampet run`'s summary and its `JUnit`
    /// report name.
    pub fn evidence(&self) -> Vec<String> {
        let mut stopped: Vec<String> = self
            .artifacts
            .iter()
            .filter(|path| EvidenceKind::new(path) != EvidenceKind::Step)
            .cloned()
            .collect();
        if stopped.len() < self.artifacts.len() {
            stopped.push(format!("{}/", evidence_folder(&self.id, self.attempt)));
        }
        stopped
    }

    /// `evidence` as full paths in the session's `folder`.
    pub fn evidence_in(&self, folder: &SessionFiles) -> Vec<String> {
        let artifacts = folder.artifacts();
        self.evidence()
            .iter()
            .map(|path| {
                let mut full = artifacts
                    .join(path.trim_end_matches('/'))
                    .display()
                    .to_string();
                if path.ends_with('/') {
                    full.push('/');
                }
                full
            })
            .collect()
    }
}

impl ProgressStep {
    pub fn is_running(&self) -> bool {
        self.result.is_none()
    }

    pub fn is_live(&self) -> bool {
        self.is_running() && !self.is_stopped
    }
}

impl RunProgress {
    pub fn new() -> Self {
        Self::default()
    }

    /// The flow that's running, the one a cancel or an error stops.
    pub fn running(&self) -> Option<&ProgressFlow> {
        self.flows.last().filter(|flow| flow.is_running())
    }

    pub fn results(&self) -> Vec<FlowRecord> {
        self.flows
            .iter()
            .filter_map(|flow| flow.decisive().result.clone())
            .collect()
    }

    pub fn count(&self, status: RunResultStatus) -> usize {
        self.flows
            .iter()
            .filter_map(|flow| flow.decisive().result.as_ref())
            .filter(|result| result.status == status)
            .count()
    }

    /// From the first entry to the terminal one, once the session has ended.
    pub fn duration(&self) -> Option<Duration> {
        let (started, ended) = (self.started_at?, self.ended_at?);
        Some(ended.duration_since(started).unwrap_or_default())
    }

    /// The verdict so far; final once `state` is terminal.
    pub fn outcome(&self) -> RunOutcome {
        RunOutcome::new(self.state, &self.results())
    }

    pub fn apply(&mut self, entry: &SessionEntry) {
        self.last_seq = entry.seq;
        self.started_at = self.started_at.or(Some(entry.at));
        match &entry.event {
            SessionEvent::StateChanged { state, error } => {
                self.state = Some(*state);
                self.error.clone_from(error);
                if state.is_terminal() {
                    self.ended_at = Some(entry.at);
                    self.stop_unfinished_work();
                }
            }
            SessionEvent::RunSelected { flows, skipped } => {
                self.selected = Some(flows.clone());
                self.skipped = skipped.iter().map(Restriction::from).collect();
            }
            SessionEvent::RunStarted { run_id, setup, .. } => {
                self.run = Some(Started {
                    id: *run_id,
                    setup: setup.clone(),
                });
            }
            SessionEvent::RunFlowStarted { flow_id } => {
                self.start_flow(flow_id);
            }
            SessionEvent::RunStepStarted {
                path,
                flow_id,
                intent,
            } => {
                if let Some(flow) = self.running_mut() {
                    flow.steps.push(ProgressStep {
                        path: path.clone(),
                        flow_id: flow_id.clone(),
                        intent: intent.clone(),
                        result: None,
                        is_stopped: false,
                    });
                }
            }
            SessionEvent::RunStepResult { step } => {
                if let Some(flow) = self.running_mut()
                    && let Some(started) = flow.steps.iter_mut().rev().find(|started| {
                        started.is_running()
                            && started.path == step.path
                            && started.flow_id == step.flow_id
                    })
                {
                    started.result = Some(step.clone());
                }
            }
            SessionEvent::ArtifactCreated { path } => match self.running_mut() {
                Some(flow) => flow.artifacts.push(path.clone()),
                None => self.artifacts.push(path.clone()),
            },
            SessionEvent::RunFlowFinished { result } => {
                if let Some(flow) = self.running_mut()
                    && flow.id == result.flow_id
                {
                    flow.result = Some(result.clone());
                }
            }
            SessionEvent::Log { level, message } => self.log.push(LogLine {
                at: entry.at,
                level: *level,
                message: message.clone(),
            }),
            // An authoring session's: a run's progress has none.
            _ => {}
        }
    }

    /// A flow that starts again right after it ended is a retry.
    fn start_flow(&mut self, id: &FlowId) {
        let mut flow = ProgressFlow::new(id.clone());
        let retried = self
            .flows
            .pop_if(|last| last.id == *id && !last.is_running());
        if let Some(mut retried) = retried {
            flow.earlier = std::mem::take(&mut retried.earlier);
            flow.attempt = retried.attempt + 1;
            flow.earlier.push(retried);
        }
        self.flows.push(flow);
    }

    fn stop_unfinished_work(&mut self) {
        for flow in self.flows.iter_mut().filter(|flow| flow.is_running()) {
            flow.is_stopped = true;
            for step in flow.steps.iter_mut().filter(|step| step.is_running()) {
                step.is_stopped = true;
            }
        }
    }

    fn running_mut(&mut self) -> Option<&mut ProgressFlow> {
        self.flows.last_mut().filter(|flow| flow.is_running())
    }

    /// A verdict for each flow the run selected, in order, then for each it skipped. A log
    /// without `runSelected` (older than it) selected the flows that started; a flow that started
    /// outside the selection, which no run writes, still gets its verdict, after the selected
    /// ones.
    pub fn verdicts(&self) -> Vec<Verdict> {
        let started: HashMap<&FlowId, &ProgressFlow> =
            self.flows.iter().map(|flow| (&flow.id, flow)).collect();
        let selected: Vec<FlowId> = self
            .selected
            .clone()
            .unwrap_or_else(|| self.flows.iter().map(|flow| flow.id.clone()).collect());
        let chosen: HashSet<&FlowId> = selected.iter().collect();
        let mut verdicts: Vec<Verdict> = selected
            .iter()
            .map(|id| match started.get(id) {
                Some(flow) => Verdict::of(flow),
                None => Verdict::NotRun(id.clone()),
            })
            .collect();
        verdicts.extend(
            self.flows
                .iter()
                .filter(|flow| !chosen.contains(&flow.id))
                .map(Verdict::of),
        );
        verdicts.extend(self.skipped.iter().cloned().map(Verdict::Skipped));
        verdicts
    }
}

/// How one flow of the run fared. `crampet run`'s summary and its `JUnit` report both render
/// `verdicts`, so they can't classify a flow differently (D51).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Verdict {
    /// It ran to its end: passed, failed or couldn't go on, as its record says.
    Finished(ProgressFlow, FlowRecord),
    /// It started and has no result: the session ended (a cancel, an error) or the log did, with
    /// it at its last step.
    Stopped(ProgressFlow),
    /// The selection left it out for the run's environment (D41).
    Skipped(Restriction),
    /// Selected, but the run didn't get to it.
    NotRun(FlowId),
}

impl Verdict {
    /// The last flow with an id wins, as a dictionary keeps the last value.
    fn of(flow: &ProgressFlow) -> Self {
        let flow = flow.decisive();
        match &flow.result {
            Some(result) => Verdict::Finished(flow.clone(), result.clone()),
            None => Verdict::Stopped(flow.clone()),
        }
    }

    pub fn flow_id(&self) -> &FlowId {
        match self {
            Verdict::Finished(flow, _) | Verdict::Stopped(flow) => &flow.id,
            Verdict::Skipped(restriction) => &restriction.flow,
            Verdict::NotRun(id) => id,
        }
    }
}
