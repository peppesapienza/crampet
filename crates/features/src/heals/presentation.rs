//! How a heal reads on screen. Pure, so it's tested without a window.

use crampet_design_system::StatusTone;
use crampet_engine::session_event::{HealClass, HealState, ReproductionOutcome};
use crampet_engine::{HealSummary, ProposalStatus};
use crampet_workspace::heals::HealViewState;

/// How a heal stands: its proposal's status when it made one, else where its session is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Outcome {
    Proposal(ProposalStatus),
    Abandoned,
    Session(HealState),
}

pub(super) fn outcome(heal: &HealSummary) -> Outcome {
    match heal.proposal {
        Some(status) => Outcome::Proposal(status),
        None if heal.is_abandoned => Outcome::Abandoned,
        None => Outcome::Session(heal.state),
    }
}

impl Outcome {
    /// The line under a row's flow: why it has no proposal, or why it can't be accepted.
    pub(super) fn summary(self) -> Option<&'static str> {
        match self {
            Outcome::Proposal(ProposalStatus::Superseded) => {
                Some("A flow it repairs has changed since")
            }
            Outcome::Proposal(_) => None,
            Outcome::Abandoned => Some("Crampet stopped before it ended"),
            Outcome::Session(state) => state_summary(state),
        }
    }
}

fn state_summary(state: HealState) -> Option<&'static str> {
    match state {
        HealState::Reproducing => Some("Running the failed flow again"),
        HealState::Triaging => Some("Finding out what kind of failure it is"),
        HealState::Healing => Some("Looking for a repair on the device"),
        HealState::Verifying => Some("Running the flow with the repair"),
        HealState::Proposed => None,
        HealState::Flaky => Some("It passed when it ran again"),
        HealState::Resolved => Some("It passes with the app's new build"),
        HealState::EnvironmentIssue => Some("The build, the device or the driver failed"),
        HealState::SuspectedRegression => Some("No repair: the app looks broken"),
        HealState::NeedsHuman => Some("No repair: it needs a person"),
        HealState::Failed => Some("The heal itself failed"),
        HealState::Cancelled => Some("Cancelled"),
    }
}

pub(super) fn outcome_title(outcome: Outcome) -> &'static str {
    match outcome {
        Outcome::Proposal(ProposalStatus::Pending) => "To review",
        Outcome::Proposal(ProposalStatus::Accepted) => "Accepted",
        Outcome::Proposal(ProposalStatus::Rejected) => "Rejected",
        Outcome::Proposal(ProposalStatus::Superseded) => "Superseded",
        Outcome::Proposal(ProposalStatus::AutoApplied) => "Applied",
        Outcome::Abandoned => "Abandoned",
        Outcome::Session(state) => match state {
            HealState::Reproducing => "Reproducing",
            HealState::Triaging => "Triaging",
            HealState::Healing => "Repairing",
            HealState::Verifying => "Verifying",
            HealState::Proposed => "Proposed",
            HealState::Flaky => "Flaky",
            HealState::Resolved => "Resolved",
            HealState::EnvironmentIssue => "Environment",
            HealState::SuspectedRegression => "Likely a bug",
            HealState::NeedsHuman => "Needs you",
            HealState::Failed => "Failed",
            HealState::Cancelled => "Cancelled",
        },
    }
}

pub(super) fn outcome_tone(outcome: Outcome) -> StatusTone {
    match outcome {
        Outcome::Proposal(ProposalStatus::Pending) => StatusTone::Agent,
        Outcome::Proposal(ProposalStatus::Accepted | ProposalStatus::AutoApplied) => {
            StatusTone::Pass
        }
        Outcome::Proposal(ProposalStatus::Rejected | ProposalStatus::Superseded)
        | Outcome::Abandoned => StatusTone::Neutral,
        Outcome::Session(state) => match state {
            HealState::Reproducing
            | HealState::Triaging
            | HealState::Healing
            | HealState::Verifying => StatusTone::Running,
            HealState::Proposed => StatusTone::Agent,
            HealState::Resolved => StatusTone::Pass,
            HealState::Flaky | HealState::EnvironmentIssue | HealState::NeedsHuman => {
                StatusTone::Attention
            }
            HealState::SuspectedRegression | HealState::Failed => StatusTone::Fail,
            HealState::Cancelled => StatusTone::Neutral,
        },
    }
}

pub(super) fn class_title(class: HealClass) -> &'static str {
    match class {
        HealClass::Drift => "Drift",
        HealClass::Regression => "Regression",
        HealClass::Flaky => "Flaky",
        HealClass::Environment => "Environment",
        HealClass::Unknown => "Unknown",
    }
}

/// Why a heal that's over has no proposal, in the session's own words where it has some.
pub(super) fn no_repair_reason(state: &HealViewState) -> Vec<String> {
    if state.is_abandoned {
        return vec!["Crampet stopped before this heal ended.".to_owned()];
    }
    let summary = state_summary(state.state).map(|text| format!("{text}."));
    let reproduced = match state.reproduced {
        Some(ReproductionOutcome::OtherFailure) => {
            Some("Run again, it failed at another step.".to_owned())
        }
        _ => None,
    };
    let error = state.error.as_ref().map(|error| error.message.clone());
    [summary, reproduced, state.why.clone(), error]
        .into_iter()
        .flatten()
        .collect()
}

#[cfg(test)]
mod tests {
    use crampet_primitives::CrampetError;
    use crampet_primitives::error::Code;

    use super::*;

    #[test]
    fn a_heal_without_a_proposal_says_why_in_the_sessions_words() {
        let state = HealViewState {
            state: HealState::NeedsHuman,
            why: Some("Triage isn't sure enough (0.4)".to_owned()),
            ..HealViewState::default()
        };
        assert_eq!(
            no_repair_reason(&state),
            [
                "No repair: it needs a person.",
                "Triage isn't sure enough (0.4)"
            ]
        );
        let failed = HealViewState {
            state: HealState::EnvironmentIssue,
            error: Some(CrampetError::new(
                Code::DriverUnavailable,
                "The driver stopped",
            )),
            ..HealViewState::default()
        };
        assert_eq!(no_repair_reason(&failed)[1], "The driver stopped");
    }

    #[test]
    fn a_proposals_status_wins_over_the_sessions_state() {
        let pending = Outcome::Proposal(ProposalStatus::Pending);
        assert_eq!(outcome_title(pending), "To review");
        assert_eq!(pending.summary(), None);
        assert!(
            Outcome::Proposal(ProposalStatus::Superseded)
                .summary()
                .is_some()
        );
    }
}
