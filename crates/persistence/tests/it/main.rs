//! The crate's integration tests, in one binary: each one more is another link.

mod event_log;
mod event_log_golden;
mod flow_files;
mod frame_track;
mod heal_repository;
mod index_golden;
mod index_store;
mod project_folder;
mod run_repository;
mod session_lock;
mod session_store;
mod snapshot_file;
#[path = "../support/mod.rs"]
mod support;
