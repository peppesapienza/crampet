//! What a session writes to its `events.ndjson`, one per line in
//! `EventLog`'s envelope (D42), and what `Engine::events` streams: the session's history, which
//! its UI state and the index (D37) are projections of.
//!
//! Payloads are the log's own types, not the domain's (D46): a domain type can change without
//! changing the format, durations are whole milliseconds and step paths are `s1/s3`. Evidence
//! stays in the session's `artifacts/`; the log names its files. Each case encodes as
//! `{"<case>":{<labels>…}}`, as Swift's `Codable` writes an enum with labelled values:
//!
//! ```text
//! {"runFlowStarted":{"flowID":"auth.sign-in-open-settings"}}
//! ```

pub mod authoring;
pub mod healing;

use std::time::SystemTime;

use crampet_device::AppState;
use crampet_execution::{
    RunResult, RunResultStatus, RunSetup, StepPath, StepResult, StepStatus, StepWarning,
};
use crampet_flows::{Flow, Restriction};
use crampet_persistence::LoggedEvent;
use crampet_persistence::event_log::Entry;
use crampet_primitives::{CrampetError, FlowId, ProjectId, RunId, SecretRedaction};
use serde::{Deserialize, Serialize};

pub use authoring::{AuthoringState, PlanQuestion, PlanRecord, TraceAction, TraceOutcome};
pub use healing::{HealClass, HealState, ReproductionOutcome};

/// An event of a session with its number and time, as its `events.ndjson` holds it (D42).
pub type SessionEntry = Entry<SessionEvent>;

/// Run, authoring and heal sessions' events. An authoring session's are `authoring…`, the plan's,
/// the trace's and the draft's, a heal session's `heal…`; both have the agents' (the `authoring`
/// and `healing` modules hold their payloads).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum SessionEvent {
    /// The session moved to `state`. A terminal state ends it, at the entry's time; `error` is
    /// why it's `error`.
    StateChanged {
        state: SessionState,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        error: Option<CrampetError>,
    },
    /// What a run session runs, logged right after `queued`: the flows its selection picked, in
    /// the order it runs them, and those it skips because they can't run in its environment
    /// (D41). A view of a past session reads from it the flows the run never got to.
    RunSelected {
        flows: Vec<FlowId>,
        skipped: Vec<SkippedFlow>,
    },
    /// A run session's run: its id, project and setup (the index's `runs` row), and the canonical
    /// text (`Flow::yaml`) of every flow its selection can reach, each once, so the version of
    /// every flow that runs can be rebuilt (D23, D37). The entry's time is when it started.
    RunStarted {
        #[serde(rename = "runID")]
        run_id: RunId,
        #[serde(rename = "projectID")]
        project_id: ProjectId,
        setup: RunSetup,
        flows: Vec<FlowText>,
    },
    RunFlowStarted {
        #[serde(rename = "flowID")]
        flow_id: FlowId,
    },
    RunStepStarted {
        path: StepPath,
        #[serde(rename = "flowID")]
        flow_id: FlowId,
        intent: String,
    },
    RunStepResult {
        step: StepRecord,
    },
    /// A file of the session's evidence was written: its path under `artifacts/` (D30).
    ArtifactCreated {
        path: String,
    },
    /// A flow's run ended, after the results of its steps. The entry's time is when.
    RunFlowFinished {
        result: FlowRecord,
    },
    Log {
        level: LogLevel,
        message: String,
    },

    // Authoring sessions (docs/03-domain-model.md, Authoring session).
    /// What an authoring session was asked for, logged first: the flow it saves is `flow_id`.
    AuthoringStarted {
        #[serde(rename = "projectID")]
        project_id: ProjectId,
        intent: String,
        #[serde(rename = "flowID")]
        flow_id: FlowId,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        environment: Option<String>,
    },
    /// The authoring session moved to `state`; a terminal one ends it, and `error` is why it
    /// `failed`.
    AuthoringStateChanged {
        state: AuthoringState,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        error: Option<CrampetError>,
    },
    PlanProposed {
        plan: PlanRecord,
    },
    /// The human's plan, replacing the last one (D52).
    PlanEdited {
        plan: PlanRecord,
    },
    PlanRevisionRequested {
        feedback: String,
    },
    PlanApproved {
        plan: PlanRecord,
    },
    /// An agent role's `claude` started on `model`, the id its alias resolved to (D12).
    AgentStarted {
        role: String,
        model: String,
    },
    /// What an agent said between its tool calls: the session's narration.
    AgentSaid {
        role: String,
        text: String,
    },
    /// What one `claude` invocation of a role spent.
    AgentSpent {
        role: String,
        turns: i64,
        #[serde(rename = "costUSD")]
        cost_usd: f64,
    },
    /// The Operator asked the human; `confirms` are the dangerous labels the tools refused in that
    /// turn, which an answer can allow once each.
    QuestionAsked {
        question: String,
        confirms: Vec<String>,
    },
    /// `confirmed` are the dangerous labels the answer allowed.
    QuestionAnswered {
        answer: String,
        confirmed: Vec<String>,
    },
    /// A device tool call the trace recorded; `trace.json` has it in full. The last of those
    /// logged together is followed by the `artifactCreated` of the screen it left,
    /// `walk~screens/<NNN>.jpg`, unless a later call had moved the device on, the device couldn't
    /// take a picture or a secret was on the screen.
    TraceAction {
        action: TraceAction,
    },
    /// The Operator declared a plan step done (`mark_step`), with the checks it made there in
    /// words.
    TraceStepMarked {
        intent: String,
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        assertions: Vec<String>,
    },
    /// The Operator called `finish`; its turn ends right after.
    TraceFinished {
        summary: String,
        assertions: Vec<String>,
    },
    /// The recording is ready for review: the summary and the checks proposed in words.
    ExplorationFinished {
        summary: String,
        assertions: Vec<String>,
    },
    RecordingRejected {
        feedback: String,
    },
    RecordingApproved {},
    /// The Synthesiser pass reviewed `deterministic`, the draft written from the trace: the
    /// `draftSynthesized` after it is the pass's version, the same text when it changed nothing.
    DraftReviewed {
        deterministic: FlowText,
    },
    /// A draft of the flow, `attempt` counting from 1, in canonical text.
    DraftSynthesized {
        attempt: i64,
        flow: FlowText,
    },
    /// How one of the draft's verification runs went: run `run` of the `runs` in a row that make
    /// it golden (`defaults.verificationRuns`), each from a clean launch.
    DraftVerified {
        attempt: i64,
        run: i64,
        runs: i64,
        result: FlowRecord,
    },
    /// The verified draft was written to the project's flows, at `path` under `.crampet/flows`.
    FlowSaved {
        #[serde(rename = "flowID")]
        flow_id: FlowId,
        path: String,
    },

    // Heal sessions (docs/03-domain-model.md, Heal session).
    /// The cause a heal session is for, logged first: step `step` of the flow `flow_id`, where
    /// `failed_flow_id`, which the session runs, and `also_failing` stopped in the run.
    HealStarted {
        #[serde(rename = "projectID")]
        project_id: ProjectId,
        #[serde(rename = "runID")]
        run_id: RunId,
        #[serde(rename = "flowID")]
        flow_id: FlowId,
        step: String,
        #[serde(rename = "failedFlowID")]
        failed_flow_id: FlowId,
        #[serde(rename = "alsoFailing")]
        also_failing: Vec<FlowId>,
    },
    /// The heal session moved to `state`; a terminal one ends it. `error` is why it `failed` or
    /// is an `environmentIssue`.
    HealStateChanged {
        state: HealState,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        error: Option<CrampetError>,
    },
    /// How one run of the failed flow went: `attempt` 1 is the reproduction, the later ones are
    /// verification runs. Its evidence is in `artifacts/<flow-id>@<attempt>/` (D30), the first's
    /// in `<flow-id>/`.
    HealFlowRun {
        attempt: u32,
        result: FlowRecord,
    },
    /// The plain rules classed a failure, with no model.
    HealClassified {
        class: HealClass,
    },
    HealReproduced {
        outcome: ReproductionOutcome,
    },
    HealTriaged {
        class: HealClass,
        confidence: f64,
        rationale: String,
    },
    /// A patch that passed the invariants, to be verified: the flow as it was and as `patched`,
    /// with the session's earlier repair of it.
    HealRepaired {
        base: FlowText,
        patched: FlowText,
        reason: String,
    },
    HealVerified {
        runs: u32,
    },
    HealVerificationFailed {
        error: CrampetError,
    },
    /// The Healer couldn't reach the step's intent.
    HealUnreachable {
        tried: String,
    },
    HealNeedsHuman {
        reason: String,
    },
}

/// Where a session is in its state machine (docs/03-domain-model.md, State machines); run
/// sessions' states for now.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum SessionState {
    Queued,
    Building,
    PreparingDevice,
    Executing,
    Completed,
    Error,
    Cancelled,
    /// The session's process died before it recorded an end (ADR-0016). A reader derives it from
    /// the lock the writer held; nothing writes it to a log.
    Abandoned,
}

impl SessionState {
    pub const ALL: [SessionState; 8] = [
        SessionState::Queued,
        SessionState::Building,
        SessionState::PreparingDevice,
        SessionState::Executing,
        SessionState::Completed,
        SessionState::Error,
        SessionState::Cancelled,
        SessionState::Abandoned,
    ];

    pub fn is_terminal(self) -> bool {
        matches!(
            self,
            SessionState::Completed
                | SessionState::Error
                | SessionState::Cancelled
                | SessionState::Abandoned
        )
    }

    /// As the log spells it.
    pub fn as_str(self) -> &'static str {
        match self {
            SessionState::Queued => "queued",
            SessionState::Building => "building",
            SessionState::PreparingDevice => "preparingDevice",
            SessionState::Executing => "executing",
            SessionState::Completed => "completed",
            SessionState::Error => "error",
            SessionState::Cancelled => "cancelled",
            SessionState::Abandoned => "abandoned",
        }
    }
}

impl SessionEvent {
    /// Whether it records the session's end.
    pub fn is_end(&self) -> bool {
        match self {
            SessionEvent::StateChanged { state, .. } => state.is_terminal(),
            SessionEvent::AuthoringStateChanged { state, .. } => state.is_terminal(),
            SessionEvent::HealStateChanged { state, .. } => state.is_terminal(),
            _ => false,
        }
    }

    pub fn state_changed(state: SessionState) -> Self {
        SessionEvent::StateChanged { state, error: None }
    }

    /// What ends a followed stream of a session whose process died: never in the log, at the time
    /// of its last write (ADR-0016).
    pub fn abandoned(seq: u64, last_write: SystemTime) -> SessionEntry {
        SessionEntry {
            seq,
            at: last_write,
            event: Self::state_changed(SessionState::Abandoned),
        }
    }

    /// The folder under `artifacts/` of the screens the Operator's actions left: `~` can't be in
    /// a `FlowId`, so no flow's evidence folder (D30) can take its name.
    pub const WALK_SCREENS_FOLDER: &str = "walk~screens";

    /// The path under `artifacts/` of the walk's `number`th screen.
    pub fn walk_screen(number: u32) -> String {
        format!("{}/{number:03}.jpg", Self::WALK_SCREENS_FOLDER)
    }
}

/// A flow's canonical text, as a run's flows are logged.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct FlowText {
    pub id: FlowId,
    /// `Flow::yaml`: two runs ran the same version when their texts are equal (D23).
    pub text: String,
}

impl From<&Flow> for FlowText {
    fn from(flow: &Flow) -> Self {
        Self {
            id: flow.id.clone(),
            text: flow.yaml(),
        }
    }
}

/// A flow the run skips (`Restriction`): the flow whose `env` leaves the run's environment out,
/// `flow_id` itself or one it calls, and that flow's `env`.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SkippedFlow {
    #[serde(rename = "flowID")]
    pub flow_id: FlowId,
    pub restricted_by: FlowId,
    pub environments: Vec<String>,
}

impl From<&Restriction> for SkippedFlow {
    fn from(restriction: &Restriction) -> Self {
        Self {
            flow_id: restriction.flow.clone(),
            restricted_by: restriction.restricted_by.clone(),
            environments: restriction.environments.clone(),
        }
    }
}

impl From<&SkippedFlow> for Restriction {
    fn from(skipped: &SkippedFlow) -> Self {
        Restriction {
            flow: skipped.flow_id.clone(),
            restricted_by: skipped.restricted_by.clone(),
            environments: skipped.environments.clone(),
        }
    }
}

/// What one step did (`StepResult`), without its snapshot and screenshot, which are evidence.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct StepRecord {
    pub path: StepPath,
    #[serde(rename = "flowID")]
    pub flow_id: FlowId,
    pub status: StepStatus,
    pub duration_ms: i64,
    pub warnings: Vec<StepWarning>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub error: Option<CrampetError>,
}

impl From<&StepResult> for StepRecord {
    fn from(step: &StepResult) -> Self {
        Self {
            path: step.path.clone(),
            flow_id: step.flow_id.clone(),
            status: step.status,
            duration_ms: milliseconds(step.duration),
            warnings: step.warnings.clone(),
            error: step.error.clone(),
        }
    }
}

/// How one flow's run ended (`RunResult`); its steps are logged as they finish, and the
/// divergence's snapshot, screenshot and crash report are evidence.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FlowRecord {
    #[serde(rename = "flowID")]
    pub flow_id: FlowId,
    pub status: RunResultStatus,
    pub duration_ms: i64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub stopped_at: Option<StepPath>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub error: Option<CrampetError>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub app_state: Option<AppState>,
}

impl From<&RunResult> for FlowRecord {
    fn from(result: &RunResult) -> Self {
        let divergence = result.divergence.as_ref();
        Self {
            flow_id: result.flow_id.clone(),
            status: result.status,
            duration_ms: milliseconds(result.duration),
            stopped_at: divergence.map(|d| d.path.clone()),
            error: divergence.map(|d| d.error.clone()),
            app_state: divergence.and_then(|d| d.app_state),
        }
    }
}

/// Whole milliseconds, rounded down, as the index keeps them (D37).
fn milliseconds(duration: std::time::Duration) -> i64 {
    i64::try_from(duration.as_millis()).unwrap_or(i64::MAX)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum LogLevel {
    Debug,
    Info,
    Warning,
    Error,
}

impl LogLevel {
    pub fn as_str(self) -> &'static str {
        match self {
            LogLevel::Debug => "debug",
            LogLevel::Info => "info",
            LogLevel::Warning => "warning",
            LogLevel::Error => "error",
        }
    }
}

// Redaction (D43, boundary 7)

impl LoggedEvent for SessionEvent {
    /// The event with each secret's value shown as `${secrets.NAME}` in its free text: error
    /// messages and hints, the texts of the alerts a step answered, log lines, and an authoring
    /// session's words (intent, plans, feedback, questions, answers, narration, the trace's
    /// texts). Ids, paths, states, environment names, a step's intent and a flow's text come from
    /// Crampet or the flow files, never from a secret's value, and are left alone, so a flow's
    /// text stays its version (D23).
    #[expect(clippy::too_many_lines, reason = "one arm per event")]
    fn redacting_secrets(&self, redaction: &SecretRedaction) -> Self {
        if redaction.is_empty() {
            return self.clone();
        }
        let text = |text: &String| redaction.redacting(text);
        let texts = |texts: &Vec<String>| texts.iter().map(|t| redaction.redacting(t)).collect();
        let error = |error: &Option<CrampetError>| error.as_ref().map(|e| e.redacting(redaction));
        match self {
            SessionEvent::StateChanged { state, error: e } => SessionEvent::StateChanged {
                state: *state,
                error: error(e),
            },
            SessionEvent::RunStepResult { step } => SessionEvent::RunStepResult {
                step: StepRecord {
                    warnings: step
                        .warnings
                        .iter()
                        .map(|w| w.redacting(redaction))
                        .collect(),
                    error: error(&step.error),
                    ..step.clone()
                },
            },
            SessionEvent::RunFlowFinished { result } => SessionEvent::RunFlowFinished {
                result: result.redacting(redaction),
            },
            SessionEvent::Log { level, message } => SessionEvent::Log {
                level: *level,
                message: text(message),
            },
            SessionEvent::AuthoringStarted {
                project_id,
                intent,
                flow_id,
                environment,
            } => SessionEvent::AuthoringStarted {
                project_id: project_id.clone(),
                intent: text(intent),
                flow_id: flow_id.clone(),
                environment: environment.clone(),
            },
            SessionEvent::AuthoringStateChanged { state, error: e } => {
                SessionEvent::AuthoringStateChanged {
                    state: *state,
                    error: error(e),
                }
            }
            SessionEvent::PlanProposed { plan } => SessionEvent::PlanProposed {
                plan: plan.redacting(redaction),
            },
            SessionEvent::PlanEdited { plan } => SessionEvent::PlanEdited {
                plan: plan.redacting(redaction),
            },
            SessionEvent::PlanApproved { plan } => SessionEvent::PlanApproved {
                plan: plan.redacting(redaction),
            },
            SessionEvent::PlanRevisionRequested { feedback } => {
                SessionEvent::PlanRevisionRequested {
                    feedback: text(feedback),
                }
            }
            SessionEvent::AgentSaid { role, text: said } => SessionEvent::AgentSaid {
                role: role.clone(),
                text: text(said),
            },
            SessionEvent::QuestionAsked { question, confirms } => SessionEvent::QuestionAsked {
                question: text(question),
                confirms: confirms.clone(),
            },
            SessionEvent::QuestionAnswered { answer, confirmed } => {
                SessionEvent::QuestionAnswered {
                    answer: text(answer),
                    confirmed: confirmed.clone(),
                }
            }
            SessionEvent::TraceAction { action } => SessionEvent::TraceAction {
                action: action.redacting(redaction),
            },
            SessionEvent::TraceStepMarked { intent, assertions } => SessionEvent::TraceStepMarked {
                intent: text(intent),
                assertions: texts(assertions),
            },
            SessionEvent::TraceFinished {
                summary,
                assertions,
            } => SessionEvent::TraceFinished {
                summary: text(summary),
                assertions: texts(assertions),
            },
            SessionEvent::ExplorationFinished {
                summary,
                assertions,
            } => SessionEvent::ExplorationFinished {
                summary: text(summary),
                assertions: texts(assertions),
            },
            SessionEvent::RecordingRejected { feedback } => SessionEvent::RecordingRejected {
                feedback: text(feedback),
            },
            SessionEvent::DraftVerified {
                attempt,
                run,
                runs,
                result,
            } => SessionEvent::DraftVerified {
                attempt: *attempt,
                run: *run,
                runs: *runs,
                result: result.redacting(redaction),
            },
            SessionEvent::HealStateChanged { state, error: e } => SessionEvent::HealStateChanged {
                state: *state,
                error: error(e),
            },
            SessionEvent::HealFlowRun { attempt, result } => SessionEvent::HealFlowRun {
                attempt: *attempt,
                result: result.redacting(redaction),
            },
            SessionEvent::HealTriaged {
                class,
                confidence,
                rationale,
            } => SessionEvent::HealTriaged {
                class: *class,
                confidence: *confidence,
                rationale: text(rationale),
            },
            SessionEvent::HealRepaired {
                base,
                patched,
                reason,
            } => SessionEvent::HealRepaired {
                base: base.clone(),
                patched: patched.clone(),
                reason: text(reason),
            },
            SessionEvent::HealVerificationFailed { error: e } => {
                SessionEvent::HealVerificationFailed {
                    error: e.redacting(redaction),
                }
            }
            SessionEvent::HealUnreachable { tried } => {
                SessionEvent::HealUnreachable { tried: text(tried) }
            }
            SessionEvent::HealNeedsHuman { reason } => SessionEvent::HealNeedsHuman {
                reason: text(reason),
            },
            // A draft's text is built from the redacted trace, and is the flow's version (D23);
            // a repaired flow with a secret in it is refused before it's logged.
            SessionEvent::HealStarted { .. }
            | SessionEvent::HealClassified { .. }
            | SessionEvent::HealReproduced { .. }
            | SessionEvent::HealVerified { .. }
            | SessionEvent::RunSelected { .. }
            | SessionEvent::RunStarted { .. }
            | SessionEvent::RunFlowStarted { .. }
            | SessionEvent::RunStepStarted { .. }
            | SessionEvent::ArtifactCreated { .. }
            | SessionEvent::AgentStarted { .. }
            | SessionEvent::AgentSpent { .. }
            | SessionEvent::RecordingApproved {}
            | SessionEvent::DraftReviewed { .. }
            | SessionEvent::DraftSynthesized { .. }
            | SessionEvent::FlowSaved { .. } => self.clone(),
        }
    }
}

impl SessionEvent {
    /// `redacting_secrets` with `secrets`' values, by name.
    #[must_use]
    pub fn redacting<K: AsRef<str>, V: AsRef<str>>(
        &self,
        secrets: impl IntoIterator<Item = (K, V)>,
    ) -> Self {
        self.redacting_secrets(&SecretRedaction::new(secrets))
    }
}

impl FlowRecord {
    fn redacting(&self, redaction: &SecretRedaction) -> Self {
        Self {
            error: self.error.as_ref().map(|e| e.redacting(redaction)),
            ..self.clone()
        }
    }
}
