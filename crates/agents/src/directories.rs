//! `FileManager+Directories.swift`.

use std::path::Path;

use crampet_primitives::CrampetError;
use crampet_primitives::error::Code;

/// Creates `directory` and any missing parents; `INTERNAL` when it can't.
pub(crate) fn ensure_directory(directory: &Path) -> Result<(), CrampetError> {
    std::fs::create_dir_all(directory).map_err(|error| {
        CrampetError::new(
            Code::Internal,
            format!("Can't create {}: {error}", directory.display()),
        )
    })
}
