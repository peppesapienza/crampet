//! The crate's integration tests, in one binary: each one more is another link.

mod auth_command;
mod author_command;
mod baseline;
mod device_command;
mod heal_command;
mod logging;
mod run_command;
mod run_report;
mod services_command;
#[path = "../support/mod.rs"]
mod support;
