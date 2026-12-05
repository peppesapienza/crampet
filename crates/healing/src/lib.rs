//! The Healing context (core domain, M11): the patch invariants (`HealPatch`, #49) so far. The
//! `HealProposal` aggregate, triage, `HealPolicy` and the `Triager`, `Healer` and
//! `ProposalRepository` ports come next. See docs/07-healing.md.
//!
//! Ported from `packages/core/Sources/Healing` (#279).

pub mod heal_patch;

pub use heal_patch::HealPatch;
