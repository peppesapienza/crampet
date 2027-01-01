//! The crate's integration tests, in one binary: each one more is another link.

mod evidence_file_name;
mod golden;
mod runner;
mod selector_matcher;
mod selector_matcher_nearest;
#[path = "../support/mod.rs"]
mod support;
mod variables;
