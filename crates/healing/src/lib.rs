//! The Healing context (core domain, M11): the heal session and its rules, the patch invariants,
//! heal proposals and the heal policy. It defines the `Triager` and `Healer` ports that
//! crampet-agents implements and the `HealRepository` that crampet-persistence implements:
//! traits only, no model and no I/O here. See docs/07-healing.md and ADR-0021.

mod cause;
mod event;
pub mod heal_patch;
mod healer;
mod policy;
mod promotion;
mod proposal;
mod repair;
mod repository;
pub mod rules;
pub mod session;
mod triage;
mod triager;

pub use cause::{Cause, causes};
pub use event::HealEvent;
pub use heal_patch::HealPatch;
pub use healer::{HealOutcome, HealTask, HealTurn, Healer};
pub use policy::HealPolicy;
pub use promotion::promotion;
pub use proposal::{Decision, HealProposal, ProposalStatus};
pub use repair::{Repair, Repairs};
pub use repository::{HealRecord, HealRepository};
pub use session::{HealSession, Origin};
pub use triage::{FailureClass, Triage};
pub use triager::{TriageRequest, Triager};
