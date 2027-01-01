//! The crate's integration tests, in one binary: each one more is another link.

mod authoring_session;
mod golden;
mod plan;
mod review_patch;
#[path = "../support/mod.rs"]
mod support;
mod synthesizer;
