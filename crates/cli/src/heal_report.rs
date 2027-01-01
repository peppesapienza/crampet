//! What `crampet` prints of a heal session: lines as it goes, then what it came to, folded from
//! the session's events so it says only what the log says.

use std::path::Path;

use crampet_engine::session_event::{
    HealClass, HealState, ReproductionOutcome, SessionEntry, SessionEvent,
};
use crampet_primitives::{CrampetError, FlowId, Listed, SessionId};

use crate::commands::shown_folder;
use crate::report::printed;

#[derive(Debug, Clone, Default, PartialEq)]
pub struct HealReport {
    /// The flow that owns the failing step.
    flow: Option<FlowId>,
    step: String,
    failed_flow: Option<FlowId>,
    also_failing: Vec<FlowId>,
    /// Set once the session has ended.
    state: Option<HealState>,
    error: Option<CrampetError>,
    /// The latest thing the session found.
    reason: Option<String>,
}

impl HealReport {
    pub fn state(&self) -> Option<HealState> {
        self.state
    }

    /// Why the session failed or couldn't use its environment.
    pub fn error(&self) -> Option<&CrampetError> {
        self.error.as_ref()
    }

    /// `auth.sign-in at s2`.
    pub fn place(&self) -> String {
        let flow = self.flow.as_ref().map_or("a flow", FlowId::as_str);
        format!("{flow} at {}", self.step)
    }

    /// The flows the cause failed besides the one that's healed.
    pub fn also_failing(&self) -> &[FlowId] {
        &self.also_failing
    }

    /// Takes in the session's next entry and returns the lines that show it.
    pub fn record(&mut self, entry: &SessionEntry) -> Vec<String> {
        match &entry.event {
            SessionEvent::HealStarted {
                flow_id,
                step,
                failed_flow_id,
                also_failing,
                ..
            } => {
                self.flow = Some(flow_id.clone());
                step.clone_into(&mut self.step);
                self.failed_flow = Some(failed_flow_id.clone());
                self.also_failing.clone_from(also_failing);
                return vec![String::new(), format!("Healing {}…", self.place())];
            }
            SessionEvent::HealStateChanged { state, error } => {
                if state.is_terminal() {
                    self.state = Some(*state);
                    self.error.clone_from(error);
                } else {
                    return vec![format!("  {}", work(*state))];
                }
            }
            SessionEvent::HealClassified { class } => {
                self.reason = Some(format!("the rules class it: {}", class_words(*class)));
            }
            SessionEvent::HealReproduced { outcome } => {
                self.reason = match outcome {
                    ReproductionOutcome::Flaky => Some("it passed when run again".to_owned()),
                    ReproductionOutcome::Resolved => {
                        Some("it passes with the app as it's now built".to_owned())
                    }
                    ReproductionOutcome::SameFailure | ReproductionOutcome::OtherFailure => None,
                };
            }
            SessionEvent::HealTriaged {
                class,
                confidence,
                rationale,
            } => {
                self.reason = Some(format!(
                    "{} (confidence {confidence:.2}): {rationale}",
                    class_words(*class)
                ));
            }
            SessionEvent::HealRepaired { reason, .. } | SessionEvent::HealNeedsHuman { reason } => {
                self.reason = Some(reason.clone());
            }
            SessionEvent::HealUnreachable { tried } => self.reason = Some(tried.clone()),
            SessionEvent::HealVerificationFailed { error } => self.reason = Some(error.line()),
            SessionEvent::Log { level, message } => return printed(*level, message),
            _ => {}
        }
        Vec::new()
    }

    /// What the session `id`, whose folder is `folder`, came to and what to do next.
    pub fn outcome(&self, id: &SessionId, cost_usd: f64, folder: &Path) -> Vec<String> {
        let (mark, words) = match self.state {
            Some(HealState::Proposed) => ("✓", "repair proposed"),
            Some(HealState::Flaky) => ("-", "flaky, nothing to repair"),
            Some(HealState::Resolved) => ("-", "resolved, nothing to repair"),
            Some(HealState::NeedsHuman) => ("✗", "needs a person"),
            Some(HealState::SuspectedRegression) => ("✗", "suspected regression"),
            Some(HealState::EnvironmentIssue) => ("✗", "environment issue"),
            Some(HealState::Cancelled) => ("✗", "cancelled"),
            _ => ("✗", "the heal failed"),
        };
        let mut lines = vec![format!("{mark} {}: {words} (${cost_usd:.2})", self.place())];
        match (&self.error, &self.reason) {
            (Some(error), _) => lines.extend(error.lines().iter().map(|line| indented(line))),
            (None, Some(reason)) => lines.extend(reason.lines().map(indented)),
            (None, None) => {}
        }
        if !self.also_failing.is_empty() {
            lines.push(indented(&if self.state == Some(HealState::Proposed) {
                unverified(&self.also_failing)
            } else {
                format!("also failing: {}", listed(&self.also_failing))
            }));
        }
        lines.push(indented(&if self.state == Some(HealState::Proposed) {
            format!("crampet proposals show {id}")
        } else {
            format!("Session: {}", shown_folder(folder))
        }));
        lines
    }
}

/// What a proposed repair says of the other flows its cause failed (ADR-0021).
pub fn unverified(flows: &[FlowId]) -> String {
    format!(
        "also failing, not run with the repair, so run again: {}",
        listed(flows)
    )
}

fn listed(flows: &[FlowId]) -> String {
    let flows: Vec<&str> = flows.iter().map(FlowId::as_str).collect();
    flows.listed()
}

fn indented(line: &str) -> String {
    format!("  {line}")
}

fn work(state: HealState) -> &'static str {
    match state {
        HealState::Reproducing => "Running the flow again…",
        HealState::Triaging => "Triaging the failure…",
        HealState::Healing => "Repairing the flow…",
        _ => "Verifying the repair…",
    }
}

/// A failure's class, as a report says it.
pub fn class_words(class: HealClass) -> &'static str {
    match class {
        HealClass::Drift => "drift",
        HealClass::Regression => "regression",
        HealClass::Flaky => "flaky",
        HealClass::Environment => "environment",
        HealClass::Unknown => "unknown",
    }
}
