//! The crate's integration tests, in one binary: each one more is another link.

mod authoring_reply;
mod doctor;
mod engine_authoring;
mod engine_background;
mod engine_build;
mod engine_config_reload;
mod engine_device_tools;
mod engine_environment;
mod engine_flow;
mod engine_frames;
mod engine_heal;
mod engine_heal_agents;
mod engine_heal_mode;
mod engine_heal_proposal;
mod engine_init;
mod engine_kept_driver;
mod engine_project;
mod engine_promotion;
mod engine_run;
mod engine_session;
#[path = "../support/heal.rs"]
mod heal;
mod junit_report;
#[path = "../support/mcp.rs"]
mod mcp;
mod project_watch;
mod run_outcome;
mod run_progress;
mod session_event;
#[path = "../support/mod.rs"]
mod support;
