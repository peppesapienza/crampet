//! Child processes (`packages/core/Sources/Processes`), shared infrastructure (ADR-0011): only
//! adapters and `engine` use it. [`ProcessRunner`] runs commands to completion, or starts
//! long-running children that log to a file (`start`) or stream stdout line by line
//! (`start_streaming`); [`ProcessRunning`] lets tests substitute a fake.
//!
//! Every stop takes the child's whole process tree (D75): a process group on Unix, a Job Object
//! on Windows. The Swift build signals only the child, so grandchildren (from `xcodebuild`,
//! `claude`) outlived a stop there (docs/spikes/08-rust-processes.md).

mod child;
mod command;
mod ffi;
mod redacting_log;
mod runner;
mod running;
mod tree;

pub use command::{ProcessCommand, ProcessOutput};
pub use runner::ProcessRunner;
pub use running::{Lines, ProcessRunning, RunningProcess, StopGrace, StreamingProcess};
pub use tree::Stop;

/// The traits are `async_trait`s, so fakes implement them with the same macro.
pub use async_trait::async_trait;
