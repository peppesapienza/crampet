//! What a heal session's transitions record.

use crampet_flows::FlowPatch;
use crampet_primitives::{CrampetError, FlowId};

use crate::cause::Cause;
use crate::rules::Reproduction;
use crate::session::State;
use crate::triage::{FailureClass, Triage};

/// What a heal session's transitions record, in order; a state change comes after the facts that
/// caused it. Engine writes them to the session's event log in its own types (#394).
#[derive(Debug, Clone, PartialEq)]
pub enum HealEvent {
    Started(Cause),
    /// The rules classed a run, with no model.
    Classified(FailureClass),
    Reproduced(Reproduction),
    Triaged(Triage),
    /// A patch that passed the invariants, to be verified.
    Repaired {
        flow_id: FlowId,
        patch: FlowPatch,
        reason: String,
    },
    VerificationPassed {
        runs: u32,
    },
    VerificationFailed(CrampetError),
    Unreachable {
        tried: String,
    },
    NeedsHuman {
        reason: String,
    },
    EnvironmentFailed(CrampetError),
    Failed(CrampetError),
    StateChanged(State),
}
