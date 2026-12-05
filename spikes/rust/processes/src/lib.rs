//! Spike for #272: `packages/core/Sources/Processes` on `tokio::process`, stopping the child's whole
//! process tree: a process group signalled with `rustix` on Unix, a Job Object on Windows.
//!
//! `CrampetError` and `SecretRedaction` are minimal stand-ins for `crampet-primitives` (#274).

mod command;
mod error;
mod redacting_log;
mod runner;
mod running;
mod tree;

pub use command::{ProcessCommand, ProcessOutput};
pub use error::{Code, CrampetError, SecretRedaction};
pub use redacting_log::RedactingLog;
pub use runner::ProcessRunner;
pub use running::{Lines, RunningProcess};
pub use tree::Stop;
