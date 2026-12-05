//! The Authoring context (core domain): `AuthoringSession`, `Plan`, the deterministic
//! `Synthesizer` and `ReviewPatch`, what the Synthesiser pass may change. It defines the `Planner`,
//! `Explorer` and `SynthesisReviewer` ports that crampet-agents implements: traits only, no model
//! here (boundaries 3, 4). See docs/06-agents.md.
//!
//! Ported from `packages/core/Sources/Authoring` (#279). Synthesis is a contract: `tests/golden/`
//! holds traces with the drafts the Swift build wrote for them.

mod event;
mod explorer;
pub mod plan;
mod planner;
pub mod review_patch;
mod reviewer;
pub mod session;
pub mod synthesizer;

pub use event::AuthoringEvent;
pub use explorer::{ExplorationOutcome, ExplorationReport, ExplorationTurn, Explorer};
pub use plan::Plan;
pub use planner::{PlanRequest, Planner, Revision};
pub use review_patch::ReviewPatch;
pub use reviewer::{ReviewRequest, SynthesisReviewer};
pub use session::AuthoringSession;
pub use synthesizer::Synthesizer;

use crampet_primitives::CrampetError;
use crampet_primitives::error::Code;

/// `INVALID_ARGS`: what Authoring refuses, from an agent or the human.
fn invalid(message: impl Into<String>) -> CrampetError {
    CrampetError::new(Code::InvalidArguments, message)
}

/// Swift's `allSatisfy(\.isWhitespace)`: true for the empty string too.
fn is_blank(text: &str) -> bool {
    text.chars().all(char::is_whitespace)
}
