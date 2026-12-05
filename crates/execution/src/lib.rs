//! The Execution context (core domain): the `Run` aggregate, the deterministic `Runner` and
//! `SelectorMatcher`. Never calls an LLM (boundary 4). See docs/device-layer/interfaces.md §1.1.
//!
//! Ported from `packages/core/Sources/Execution` (#278). The serde shapes of results, divergences
//! and runs match the Swift `Codable` output (`tests/golden/serde.tsv`), and the matcher answers
//! as Swift's for every fixture flow's selectors (`tests/golden/selector-table.tsv`).

mod base64;
mod evidence;
mod execution;
mod matcher;
mod result;
mod run;
mod runner;
mod variables;

pub use evidence::{
    EvidenceContents, EvidenceFile, EvidenceFormat, EvidenceKind, EvidenceName, evidence_folder,
};
pub use execution::Missing;
pub use matcher::{Candidate, Likeness, LikenessKey, LikenessKind, Match, SelectorMatcher, Source};
pub use result::{
    Divergence, RunEvent, RunResult, RunResultStatus, StepPath, StepResult, StepStatus, StepWarning,
};
pub use run::{
    HealMode, RecordedResult, RecordedStep, Revision, Run, RunRepository, RunSetup, RunStatus,
    Trigger,
};
pub use runner::{AppUnderTest, Configuration, FlowSource, Runner, Screenshots};
pub use variables::{SecretSource, Variables};
