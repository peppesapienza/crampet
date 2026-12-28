//! The payloads of a heal session's events, in the log's own types (D46), so Healing's state
//! machine and classes can change without changing the format.

use crampet_healing::FailureClass;
use crampet_healing::rules::Reproduction;
use crampet_healing::session::State;
use serde::{Deserialize, Serialize};

/// Where a heal session is (docs/03-domain-model.md, Heal session).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum HealState {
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

impl HealState {
    pub fn is_terminal(self) -> bool {
        !matches!(
            self,
            HealState::Reproducing
                | HealState::Triaging
                | HealState::Healing
                | HealState::Verifying
        )
    }
}

impl From<State> for HealState {
    fn from(state: State) -> Self {
        match state {
            State::Reproducing => HealState::Reproducing,
            State::Triaging => HealState::Triaging,
            State::Healing => HealState::Healing,
            State::Verifying => HealState::Verifying,
            State::Proposed => HealState::Proposed,
            State::Flaky => HealState::Flaky,
            State::Resolved => HealState::Resolved,
            State::EnvironmentIssue => HealState::EnvironmentIssue,
            State::SuspectedRegression => HealState::SuspectedRegression,
            State::NeedsHuman => HealState::NeedsHuman,
            State::Failed => HealState::Failed,
            State::Cancelled => HealState::Cancelled,
        }
    }
}

/// What a failure was found to be.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum HealClass {
    Drift,
    Regression,
    Flaky,
    Environment,
    Unknown,
}

impl From<FailureClass> for HealClass {
    fn from(class: FailureClass) -> Self {
        match class {
            FailureClass::Drift => HealClass::Drift,
            FailureClass::Regression => HealClass::Regression,
            FailureClass::Flaky => HealClass::Flaky,
            FailureClass::Environment => HealClass::Environment,
            FailureClass::Unknown => HealClass::Unknown,
        }
    }
}

/// What running the failed flow again showed.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum ReproductionOutcome {
    Flaky,
    Resolved,
    SameFailure,
    OtherFailure,
}

impl From<Reproduction> for ReproductionOutcome {
    fn from(reproduction: Reproduction) -> Self {
        match reproduction {
            Reproduction::Flaky => ReproductionOutcome::Flaky,
            Reproduction::Resolved => ReproductionOutcome::Resolved,
            Reproduction::SameFailure => ReproductionOutcome::SameFailure,
            Reproduction::OtherFailure => ReproductionOutcome::OtherFailure,
        }
    }
}
