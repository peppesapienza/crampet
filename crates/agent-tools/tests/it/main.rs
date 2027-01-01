//! The crate's integration tests, in one binary: each one more is another link.

mod agent_tool_server;
mod device_tools;
mod fill_secret;
mod guards;
mod heal_tools;
mod lifecycle_relauncher;
mod navigation_tools;
#[path = "../support/mod.rs"]
mod support;
mod trace_recording;
mod turn_tools;
