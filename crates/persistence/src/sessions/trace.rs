//! An authoring session's `trace.json`.

use std::fs;

use crampet_device::InteractionTrace;
use crampet_primitives::CrampetError;
use crampet_primitives::error::Code;
use crampet_primitives::json::{self, Slashes};

use super::SessionFolder;
use crate::write_atomically;

impl SessionFolder {
    /// Writes `trace` to `trace.json`, replacing the last one: a trace only grows until a
    /// rejected recording starts it over, so the latest write has all of the current one.
    /// `STORAGE_FAILED` when it can't be written.
    pub fn write_trace(&self, trace: &InteractionTrace) -> Result<(), CrampetError> {
        let written = fs::create_dir_all(&self.path)
            .map_err(|error| error.to_string())
            .and_then(|()| {
                json::to_string(trace, Slashes::Plain).map_err(|error| error.to_string())
            })
            .and_then(|data| {
                write_atomically(&self.trace(), data.as_bytes()).map_err(|error| error.to_string())
            });
        written.map_err(|error| {
            CrampetError::new(
                Code::StorageFailed,
                format!("Couldn't write the trace to {}", self.trace().display()),
            )
            .with_hint(error)
        })
    }

    /// The trace `write_trace` wrote. `STORAGE_FAILED` when it's missing or doesn't read.
    pub fn read_trace(&self) -> Result<InteractionTrace, CrampetError> {
        let read = fs::read(self.trace())
            .map_err(|error| error.to_string())
            .and_then(|data| serde_json::from_slice(&data).map_err(|error| error.to_string()));
        read.map_err(|error| {
            CrampetError::new(
                Code::StorageFailed,
                format!("Couldn't read the trace at {}", self.trace().display()),
            )
            .with_hint(error)
        })
    }
}
