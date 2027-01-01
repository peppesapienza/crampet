//! The crate's integration tests, in one binary: each one more is another link.

mod claude_code_checks;
mod claude_code_cli;
mod claude_code_configuration;
mod claude_code_sign_in;
mod claude_code_turn;
mod golden;
mod healer_agent;
mod keychain_api_key_store;
mod linux_key_store;
mod live;
mod login_shell;
mod operator_agent;
mod planner_agent;
#[path = "../support/mod.rs"]
mod support;
mod synthesis_reviewer_agent;
mod triager_agent;
