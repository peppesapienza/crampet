//! Repairing one cause of failure: the heal session's state machine.

use std::collections::{HashMap, HashSet};
use std::fmt;
use std::time::SystemTime;

use crampet_execution::{Divergence, RunResult};
use crampet_flows::StepId;
use crampet_primitives::error::Code;
use crampet_primitives::{CrampetError, FlowId, ProjectId, RunId, SessionId};
use serde::{Deserialize, Serialize};

use crate::cause::Cause;
use crate::event::HealEvent;
use crate::healer::HealOutcome;
use crate::proposal::HealProposal;
use crate::repair::{Repair, Repairs};
use crate::rules::{self, Reproduction};
use crate::triage::{FailureClass, Triage};

/// Steps one session repairs at most (D87).
pub const MAX_REPAIRS: usize = 3;
/// Patches one session tries at most for one step (D87).
pub const MAX_TRIES_PER_STEP: usize = 2;

/// Repairing one cause of failure: the aggregate of the Healing context and its state machine
/// (docs/03-domain-model.md, Heal session; ADR-0021).
///
/// Like `AuthoringSession`, it decides and Engine acts: Engine runs the flow and the agents and
/// feeds what they return to `handle`. Each input either moves the session and returns the
/// events that record it, or fails with `INVALID_ARGS` and leaves the session as it was.
#[derive(Debug, Clone, PartialEq)]
pub struct HealSession {
    origin: Origin,
    cause: Cause,
    state: State,
    class: Option<FailureClass>,
    /// The failure being triaged or healed.
    divergence: Option<Divergence>,
    triage: Option<Triage>,
    least_sure_triage: Option<Triage>,
    /// The repairs a verification run got past.
    repairs: Repairs,
    /// `repairs` with the one being verified, and the steps that one is about.
    candidate: Option<Candidate>,
    repaired_steps: usize,
    tries: HashMap<(FlowId, StepId), usize>,
    retry: Option<CrampetError>,
    verification_runs: u32,
}

/// What a session is for, fixed when it starts.
#[derive(Debug, Clone, PartialEq)]
pub struct Origin {
    pub id: SessionId,
    pub project_id: ProjectId,
    pub run_id: RunId,
    /// The app under test, whose crash is a regression.
    pub app_id: String,
}

#[derive(Debug, Clone, PartialEq)]
struct Candidate {
    repairs: Repairs,
    flow_id: FlowId,
    /// The repaired step and those its patch inserted: failing at one is failing the repair.
    steps: HashSet<StepId>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum State {
    Reproducing,
    Triaging,
    Healing,
    Verifying,
    Proposed,
    Flaky,
    Resolved,
    EnvironmentIssue,
    SuspectedRegression,
    NeedsHuman,
    Failed,
    Cancelled,
}

impl State {
    pub const ALL: [State; 12] = [
        State::Reproducing,
        State::Triaging,
        State::Healing,
        State::Verifying,
        State::Proposed,
        State::Flaky,
        State::Resolved,
        State::EnvironmentIssue,
        State::SuspectedRegression,
        State::NeedsHuman,
        State::Failed,
        State::Cancelled,
    ];

    pub fn is_terminal(self) -> bool {
        !matches!(
            self,
            State::Reproducing | State::Triaging | State::Healing | State::Verifying
        )
    }

    /// As the event log and the index spell it.
    pub fn as_str(self) -> &'static str {
        match self {
            State::Reproducing => "reproducing",
            State::Triaging => "triaging",
            State::Healing => "healing",
            State::Verifying => "verifying",
            State::Proposed => "proposed",
            State::Flaky => "flaky",
            State::Resolved => "resolved",
            State::EnvironmentIssue => "environmentIssue",
            State::SuspectedRegression => "suspectedRegression",
            State::NeedsHuman => "needsHuman",
            State::Failed => "failed",
            State::Cancelled => "cancelled",
        }
    }
}

impl fmt::Display for State {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

/// What moves a session: the results of what Engine ran.
#[derive(Debug, Clone, PartialEq)]
pub enum Input {
    /// The failed flow ran again from clean state.
    Reproduced {
        result: Box<RunResult>,
        /// Whether the app's build is the run's.
        same_build: bool,
    },
    Triaged(Triage),
    Healed(HealOutcome),
    /// Every verification run passed, with `repairs` in place.
    Verified {
        runs: u32,
    },
    /// The first verification run that didn't pass.
    VerificationFailed(Box<RunResult>),
    /// The Triager or the Healer gave no answer: a spent budget, or an agent that failed.
    AgentFailed(CrampetError),
    /// The build, the device or the driver failed.
    EnvironmentFailed(CrampetError),
    Fail(CrampetError),
    Cancel,
}

impl Input {
    /// What it asks for, as an error names it: "Can't take a triage while …".
    fn action(&self) -> &'static str {
        match self {
            Input::Reproduced { .. } => "take a reproduction",
            Input::Triaged(_) => "take a triage",
            Input::Healed(_) => "take a repair",
            Input::Verified { .. } | Input::VerificationFailed(_) => "take a verification",
            Input::AgentFailed(_) => "take an agent's failure",
            Input::EnvironmentFailed(_) => "take an environment failure",
            Input::Fail(_) => "fail",
            Input::Cancel => "cancel",
        }
    }
}

impl HealSession {
    /// A session for `cause`, whose failed flow ended as `result`: `reproducing`, or already at
    /// its end when the rules class the failure.
    pub fn start(
        origin: Origin,
        cause: Cause,
        result: &RunResult,
    ) -> Result<(Self, Vec<HealEvent>), CrampetError> {
        let Some(divergence) = result.divergence.clone() else {
            return Err(invalid("A passed flow has nothing to heal"));
        };
        let mut session = Self::new(origin, cause, State::Reproducing);
        session.divergence = Some(divergence);
        let mut events = vec![HealEvent::Started(session.cause.clone())];
        match rules::classify(result, &session.origin.app_id) {
            Some(class) => events.extend(session.classed(class)),
            None => events.push(HealEvent::StateChanged(State::Reproducing)),
        }
        Ok((session, events))
    }

    /// A session that promotes a fallback that passed: `proposed` at once, with no device and no
    /// agent (D87).
    pub fn promotion(origin: Origin, cause: Cause, repair: Repair) -> (Self, Vec<HealEvent>) {
        let mut session = Self::new(origin, cause, State::Proposed);
        let mut events = vec![HealEvent::Started(session.cause.clone()), repaired(&repair)];
        session.repairs = Repairs::from(repair);
        events.push(HealEvent::StateChanged(State::Proposed));
        (session, events)
    }

    fn new(origin: Origin, cause: Cause, state: State) -> Self {
        Self {
            origin,
            cause,
            state,
            class: None,
            divergence: None,
            triage: None,
            least_sure_triage: None,
            repairs: Repairs::default(),
            candidate: None,
            repaired_steps: 0,
            tries: HashMap::new(),
            retry: None,
            verification_runs: 0,
        }
    }

    pub fn origin(&self) -> &Origin {
        &self.origin
    }

    pub fn cause(&self) -> &Cause {
        &self.cause
    }

    pub fn state(&self) -> State {
        self.state
    }

    /// What the last failure was found to be, by the rules or by triage.
    pub fn class(&self) -> Option<FailureClass> {
        self.class
    }

    /// The failure to triage or heal: the latest run's.
    pub fn divergence(&self) -> Option<&Divergence> {
        self.divergence.as_ref()
    }

    /// The triage of that failure, once there is one.
    pub fn triage(&self) -> Option<&Triage> {
        self.triage.as_ref()
    }

    /// The repairs to run the flow with: while `verifying`, the new one too.
    pub fn repairs(&self) -> &Repairs {
        self.candidate
            .as_ref()
            .map_or(&self.repairs, |candidate| &candidate.repairs)
    }

    /// While `healing` again after a failed verification: why it failed (`HealTurn::Retry`).
    pub fn retry(&self) -> Option<&CrampetError> {
        self.retry.as_ref()
    }

    /// Once `proposed`.
    pub fn proposal(&self, cost_usd: f64, created_at: SystemTime) -> Option<HealProposal> {
        (self.state == State::Proposed).then(|| HealProposal {
            id: self.origin.id,
            project_id: self.origin.project_id.clone(),
            run_id: self.origin.run_id,
            flow_id: self.cause.failed_flow.clone(),
            also_failing: self.cause.also_failing.clone(),
            triage: self.least_sure_triage.clone(),
            repairs: self.repairs.clone(),
            verification_runs: self.verification_runs,
            cost_usd,
            created_at,
        })
    }

    /// Applies `input` and returns the events it caused, the state change last. An input the
    /// current state doesn't take, or an invalid one, fails and changes nothing.
    pub fn handle(&mut self, input: Input) -> Result<Vec<HealEvent>, CrampetError> {
        let mut next = self.clone();
        let events = next.apply(input)?;
        *self = next;
        Ok(events)
    }

    fn apply(&mut self, input: Input) -> Result<Vec<HealEvent>, CrampetError> {
        match (self.state, input) {
            (State::Reproducing, Input::Reproduced { result, same_build }) => {
                self.reproduced(*result, same_build)
            }
            (State::Triaging, Input::Triaged(triage)) => Ok(self.triaged(triage)),
            (State::Healing, Input::Healed(HealOutcome::Repaired { patch, reason })) => {
                self.check_patched_flow(&patch.base.id)?;
                Ok(self.verify(Repair {
                    patch: *patch,
                    reason,
                }))
            }
            (State::Healing, Input::Healed(HealOutcome::Unreachable { tried })) => Ok(self.after(
                vec![HealEvent::Unreachable { tried }],
                State::SuspectedRegression,
            )),
            (State::Verifying, Input::Verified { runs }) => {
                if runs == 0 {
                    return Err(invalid("A repair needs a verification run"));
                }
                self.keep_candidate();
                self.verification_runs = runs;
                Ok(self.after(
                    vec![HealEvent::VerificationPassed { runs }],
                    State::Proposed,
                ))
            }
            (State::Verifying, Input::VerificationFailed(result)) => {
                self.verification_failed(*result)
            }
            (State::Triaging | State::Healing, Input::AgentFailed(error)) => {
                Ok(self.needs_human(error.to_string()))
            }
            (state, Input::EnvironmentFailed(error)) if !state.is_terminal() => {
                self.class = Some(FailureClass::Environment);
                Ok(self.after(
                    vec![HealEvent::EnvironmentFailed(error)],
                    State::EnvironmentIssue,
                ))
            }
            (state, Input::Fail(error)) if !state.is_terminal() => {
                Ok(self.after(vec![HealEvent::Failed(error)], State::Failed))
            }
            (state, Input::Cancel) if !state.is_terminal() => {
                Ok(self.after(Vec::new(), State::Cancelled))
            }
            (_, input) => Err(invalid(format!(
                "Can't {} while the heal session is {}",
                input.action(),
                self.state
            ))),
        }
    }

    fn reproduced(
        &mut self,
        result: RunResult,
        same_build: bool,
    ) -> Result<Vec<HealEvent>, CrampetError> {
        if let Some(class) = rules::classify(&result, &self.origin.app_id) {
            self.divergence = result.divergence;
            return Ok(self.classed(class));
        }
        // `start` set it on the way in.
        let Some(first) = &self.divergence else {
            return Err(invalid("The session has no failure to reproduce"));
        };
        let reproduction = rules::reproduction(first, &result, same_build);
        let facts = vec![HealEvent::Reproduced(reproduction)];
        Ok(match reproduction {
            Reproduction::Flaky => {
                self.class = Some(FailureClass::Flaky);
                self.after(facts, State::Flaky)
            }
            Reproduction::Resolved => self.after(facts, State::Resolved),
            Reproduction::SameFailure | Reproduction::OtherFailure => {
                self.divergence = result.divergence;
                self.after(facts, State::Triaging)
            }
        })
    }

    /// The end of a session whose failure the rules class: regression or environment.
    fn classed(&mut self, class: FailureClass) -> Vec<HealEvent> {
        self.class = Some(class);
        let state = if class == FailureClass::Regression {
            State::SuspectedRegression
        } else {
            State::EnvironmentIssue
        };
        self.after(vec![HealEvent::Classified(class)], state)
    }

    fn triaged(&mut self, triage: Triage) -> Vec<HealEvent> {
        self.class = Some(triage.class());
        self.triage = Some(triage.clone());
        let mut events = vec![HealEvent::Triaged(triage.clone())];
        if !triage.is_confident() {
            let confidence = triage.confidence();
            events.extend(self.needs_human(format!("Triage isn't sure enough ({confidence})")));
            return events;
        }
        match triage.class() {
            FailureClass::Drift => {
                self.retry = None;
                let is_least_sure = self
                    .least_sure_triage
                    .as_ref()
                    .is_none_or(|least| triage.confidence() < least.confidence());
                if is_least_sure {
                    self.least_sure_triage = Some(triage);
                }
                self.try_healing(events)
            }
            FailureClass::Regression => self.after(events, State::SuspectedRegression),
            FailureClass::Environment => self.after(events, State::EnvironmentIssue),
            // Only running the flow again shows it's flaky, and that was done.
            FailureClass::Flaky | FailureClass::Unknown => {
                events.extend(self.needs_human("Triage can't say why it failed".to_owned()));
                events
            }
        }
    }

    /// To `healing`, unless the failing step has had its tries.
    fn try_healing(&mut self, mut facts: Vec<HealEvent>) -> Vec<HealEvent> {
        let Some((flow, step)) = self.divergence.as_ref().and_then(rules::failing_step) else {
            facts.extend(self.needs_human("The flow didn't fail at a step".to_owned()));
            return facts;
        };
        let step = step.clone();
        let tries = self.tries.entry((flow.clone(), step.clone())).or_default();
        if *tries == MAX_TRIES_PER_STEP {
            facts.extend(self.needs_human(format!(
                "Step `{step}` still fails after {MAX_TRIES_PER_STEP} repairs"
            )));
            return facts;
        }
        *tries += 1;
        self.after(facts, State::Healing)
    }

    fn check_patched_flow(&self, patched: &FlowId) -> Result<(), CrampetError> {
        let owner = self.divergence.as_ref().map(|d| &d.flow_id);
        if owner != Some(patched) {
            return Err(invalid(format!(
                "A repair patches the flow that owns the failing step, not `{patched}`"
            )));
        }
        Ok(())
    }

    fn verify(&mut self, repair: Repair) -> Vec<HealEvent> {
        self.retry = None;
        let fact = repaired(&repair);
        let flow_id = repair.flow_id().clone();
        let base = &repair.patch.base;
        let mut steps: HashSet<StepId> = repair
            .patch
            .patched
            .steps
            .iter()
            .filter(|step| base.step(step.id.as_str()).is_none())
            .map(|step| step.id.clone())
            .collect();
        steps.extend(
            self.divergence
                .iter()
                .filter_map(rules::failing_step)
                .map(|(_, step)| step.clone()),
        );
        match self.repairs.with(repair) {
            Ok(repairs) => {
                self.candidate = Some(Candidate {
                    repairs,
                    flow_id,
                    steps,
                });
                self.after(vec![fact], State::Verifying)
            }
            // With the flow's earlier repair it's more than a heal may do.
            Err(violation) => self.needs_human(violation.to_string()),
        }
    }

    fn verification_failed(&mut self, result: RunResult) -> Result<Vec<HealEvent>, CrampetError> {
        let class = rules::classify(&result, &self.origin.app_id);
        let Some(divergence) = result.divergence else {
            return Err(invalid("A passed run isn't a failed verification"));
        };
        let failed = HealEvent::VerificationFailed(divergence.error.clone());
        if let Some(class) = class {
            let mut events = vec![failed];
            events.extend(self.classed(class));
            return Ok(events);
        }
        let is_the_repair = self.candidate.as_ref().is_some_and(|candidate| {
            rules::failing_step(&divergence).is_some_and(|(flow, step)| {
                *flow == candidate.flow_id && candidate.steps.contains(step)
            })
        });
        let events = vec![failed];
        if is_the_repair {
            self.candidate = None;
            self.retry = Some(divergence.error);
            // An inserted step that fails still counts against the step being repaired.
            return Ok(self.try_healing(events));
        }
        // The run got past the repair, so it stands and this is a new failure.
        self.keep_candidate();
        self.divergence = Some(divergence);
        self.triage = None;
        self.repaired_steps += 1;
        if self.repaired_steps == MAX_REPAIRS {
            let mut events = events;
            events.extend(
                self.needs_human(format!("The flow still fails after {MAX_REPAIRS} repairs")),
            );
            return Ok(events);
        }
        Ok(self.after(events, State::Triaging))
    }

    fn keep_candidate(&mut self) {
        if let Some(candidate) = self.candidate.take() {
            self.repairs = candidate.repairs;
        }
    }

    fn needs_human(&mut self, reason: String) -> Vec<HealEvent> {
        self.after(vec![HealEvent::NeedsHuman { reason }], State::NeedsHuman)
    }

    /// `facts`, then the move to `state`.
    fn after(&mut self, mut facts: Vec<HealEvent>, state: State) -> Vec<HealEvent> {
        self.state = state;
        facts.push(HealEvent::StateChanged(state));
        facts
    }
}

fn repaired(repair: &Repair) -> HealEvent {
    HealEvent::Repaired {
        flow_id: repair.flow_id().clone(),
        patch: repair.patch.patch.clone(),
        reason: repair.reason.clone(),
    }
}

#[track_caller]
fn invalid(message: impl Into<String>) -> CrampetError {
    CrampetError::new(Code::InvalidArguments, message)
}
