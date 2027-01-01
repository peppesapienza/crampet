use crampet_engine::session_event::{
    FlowRecord, HealClass, HealState, ReproductionOutcome, SessionEntry, SessionEvent, SessionState,
};
use crampet_primitives::{CrampetError, FlowId, RunId};

/// The failure a heal session is for, from its first event.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HealCause {
    pub run: RunId,
    /// The flow that owns the failing step.
    pub flow: FlowId,
    pub step: String,
    /// The flow the session runs.
    pub failed_flow: FlowId,
    pub also_failing: Vec<FlowId>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct TriageView {
    pub class: HealClass,
    /// From 0 to 1.
    pub confidence: f64,
    pub rationale: String,
}

/// One run of the failed flow: the first reproduces it, the later ones verify a repair.
#[derive(Debug, Clone, PartialEq)]
pub struct FlowRun {
    pub attempt: u32,
    pub result: FlowRecord,
}

/// What a heal session's page shows of its log: a pure fold of its entries.
#[derive(Debug, Clone, PartialEq)]
pub struct HealViewState {
    pub last_seq: u64,
    pub state: HealState,
    /// Its process died before the session ended (ADR-0016).
    pub is_abandoned: bool,
    /// Why it `failed` or is an `environmentIssue`.
    pub error: Option<CrampetError>,
    pub cause: Option<HealCause>,
    /// What the plain rules or triage found the failure to be.
    pub class: Option<HealClass>,
    pub reproduced: Option<ReproductionOutcome>,
    pub triage: Option<TriageView>,
    /// What the session says of why it needs a person, or what the Healer tried.
    pub why: Option<String>,
    /// How many runs in a row passed with the repairs.
    pub verified_runs: Option<u32>,
    pub runs: Vec<FlowRun>,
    /// The files the log announced, as paths under `artifacts/`.
    pub artifacts: Vec<String>,
}

impl Default for HealViewState {
    fn default() -> Self {
        Self {
            last_seq: 0,
            state: HealState::Reproducing,
            is_abandoned: false,
            error: None,
            cause: None,
            class: None,
            reproduced: None,
            triage: None,
            why: None,
            verified_runs: None,
            runs: Vec::new(),
            artifacts: Vec::new(),
        }
    }
}

impl HealViewState {
    pub fn is_over(&self) -> bool {
        self.is_abandoned || self.state.is_terminal()
    }

    pub fn apply(&mut self, entry: &SessionEntry) {
        self.last_seq = entry.seq;
        match &entry.event {
            SessionEvent::HealStarted {
                run_id,
                flow_id,
                step,
                failed_flow_id,
                also_failing,
                ..
            } => {
                self.cause = Some(HealCause {
                    run: *run_id,
                    flow: flow_id.clone(),
                    step: step.clone(),
                    failed_flow: failed_flow_id.clone(),
                    also_failing: also_failing.clone(),
                });
            }
            SessionEvent::HealStateChanged { state, error } => {
                self.state = *state;
                self.error.clone_from(error);
            }
            // Only a reader says this one: the log of a process that died has no end.
            SessionEvent::StateChanged {
                state: SessionState::Abandoned,
                ..
            } => self.is_abandoned = true,
            SessionEvent::HealFlowRun { attempt, result } => self.runs.push(FlowRun {
                attempt: *attempt,
                result: result.clone(),
            }),
            SessionEvent::HealClassified { class } => self.class = Some(*class),
            SessionEvent::HealReproduced { outcome } => self.reproduced = Some(*outcome),
            SessionEvent::HealTriaged {
                class,
                confidence,
                rationale,
            } => {
                self.class = Some(*class);
                self.triage = Some(TriageView {
                    class: *class,
                    confidence: *confidence,
                    rationale: rationale.clone(),
                });
            }
            SessionEvent::HealVerified { runs } => self.verified_runs = Some(*runs),
            SessionEvent::HealUnreachable { tried } => self.why = Some(tried.clone()),
            SessionEvent::HealNeedsHuman { reason } => self.why = Some(reason.clone()),
            SessionEvent::ArtifactCreated { path } => self.artifacts.push(path.clone()),
            _ => {}
        }
    }
}
