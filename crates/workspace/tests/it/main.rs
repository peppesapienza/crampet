//! The crate's integration tests, in one binary: each one more is another link.

mod agent_sign_in_model;
mod authoring_feed;
mod authoring_model;
mod authoring_view_state;
mod device_mirror_model;
mod evidence_model;
mod flows_model;
mod frame_rate;
mod heals_model;
mod project_window_model;
mod recorded_run;
mod replay;
mod run_model;
mod run_setup_model;
mod run_view_state;
mod session_list_model;
mod session_replay;
#[path = "../support/mod.rs"]
mod support;
mod synthesis_review;
mod welcome_model;
