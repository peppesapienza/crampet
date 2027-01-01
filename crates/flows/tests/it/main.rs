//! The crate's integration tests, in one binary: each one more is another link.

mod flow_coverage;
mod flow_diff;
mod flow_library;
mod flow_patch;
mod flow_reading;
mod flow_writing;
mod golden;
mod selector_and_template;
#[path = "../support/mod.rs"]
mod support;
