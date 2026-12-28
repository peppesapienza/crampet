use std::collections::HashMap;
use std::ops::Deref;

use crampet_engine::RunOutcome;
use crampet_engine::progress::{ProgressStep, RunProgress};
use crampet_engine::session_event::{SessionEntry, SessionEvent, SessionState};

use crampet_execution::{RunResultStatus, StepPath};
use crampet_flows::{Flow, Step};
use crampet_primitives::FlowId;

use crate::flows::StepRow;

/// What the Runs screen shows of a run session: Engine's `RunProgress`, the fold `crampet run`
/// prints too, so the app and the CLI can't tell a log differently. Its fields read through
/// (`state.flows`, by `Deref`); what only the app needs is added here.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct RunViewState {
    progress: RunProgress,
    /// The flows the run read, called ones included, as `runStarted` gives their texts: what names
    /// a flow and its steps' actions. A text that doesn't read is left out.
    definitions: HashMap<FlowId, Flow>,
    /// The last phase the session reached before it ended: where an error or a cancel stopped it.
    reached_phase: Option<SessionState>,
}

impl Deref for RunViewState {
    type Target = RunProgress;

    fn deref(&self) -> &RunProgress {
        &self.progress
    }
}

impl RunViewState {
    pub fn progress(&self) -> &RunProgress {
        &self.progress
    }

    pub fn definitions(&self) -> &HashMap<FlowId, Flow> {
        &self.definitions
    }

    pub fn reached_phase(&self) -> SessionState {
        self.reached_phase.unwrap_or(SessionState::Queued)
    }

    /// Queued until the first entry says otherwise.
    pub fn phase(&self) -> SessionState {
        self.progress.state.unwrap_or(SessionState::Queued)
    }

    /// The run's verdict, as `crampet run` gives it, once the session has ended.
    pub fn outcome(&self) -> Option<RunOutcome> {
        self.phase().is_terminal().then(|| self.progress.outcome())
    }

    pub fn finished_flow_count(&self) -> usize {
        self.progress
            .flows
            .iter()
            .filter(|f| !f.is_running())
            .count()
    }

    pub fn passed_flow_count(&self) -> usize {
        self.progress.count(RunResultStatus::Passed)
    }

    /// Failed or errored.
    pub fn failed_flow_count(&self) -> usize {
        self.progress.count(RunResultStatus::Failed) + self.progress.count(RunResultStatus::Error)
    }

    /// The flow's name, once the run has started.
    pub fn name(&self, flow: &FlowId) -> Option<&str> {
        self.definitions.get(flow).map(|f| f.name.as_str())
    }

    /// The step as its flow file writes it; `None` for a precondition or a flow that didn't read.
    pub fn definition(&self, step: &ProgressStep) -> Option<StepRow> {
        self.step_in(&step.path, &step.flow_id).map(StepRow::new)
    }

    /// The step at `path` of `flow`'s run as its flow file writes it, in a called flow too; `None`
    /// for a precondition or a flow that didn't read.
    pub fn step(&self, path: &StepPath, flow: &FlowId) -> Option<&Step> {
        let progress = self.progress.flows.iter().find(|f| &f.id == flow)?;
        let owner = progress
            .steps
            .iter()
            .rev()
            .find(|s| &s.path == path)
            .map_or(flow, |s| &s.flow_id);
        self.step_in(path, owner)
    }

    /// The step `path` ends at, in the flow file of `owner`: the flow or called flow it's in.
    fn step_in(&self, path: &StepPath, owner: &FlowId) -> Option<&Step> {
        let id = path.ids.last()?;
        self.definitions
            .get(owner)?
            .steps
            .iter()
            .find(|s| &s.id == id)
    }

    pub fn apply(&mut self, entry: &SessionEntry) {
        self.progress.apply(entry);
        match &entry.event {
            SessionEvent::StateChanged { state, .. } if !state.is_terminal() => {
                self.reached_phase = Some(*state);
            }
            SessionEvent::RunStarted { flows, .. } => {
                for flow in flows {
                    match Flow::parse(&flow.text, None) {
                        Ok(read) => {
                            self.definitions.insert(flow.id.clone(), read);
                        }
                        Err(_) => {
                            self.definitions.remove(&flow.id);
                        }
                    }
                }
            }
            _ => {}
        }
    }
}
