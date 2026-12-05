//! Where this machine's store is: `crampet.sqlite`, the sessions' folders and the build caches
//! (docs/02-architecture.md §5).

use std::ffi::OsStr;
use std::path::PathBuf;

use crampet_primitives::CrampetError;
use crampet_primitives::error::Code;
use directories::BaseDirs;

/// The variable that moves the store elsewhere, for tests and the parity harness, so they don't
/// touch the real one.
pub const STORE_VARIABLE: &str = "CRAMPET_STORE";

/// The index's file in the store at `location`.
pub fn index_file(location: &std::path::Path) -> PathBuf {
    location.join("crampet.sqlite")
}

/// The store: `$CRAMPET_STORE` when it's set and not empty, otherwise `Crampet` in the OS's data
/// folder, `~/Library/Application Support/Crampet` on macOS (the Swift build's, so both builds
/// share sessions, 13 §8), `$XDG_DATA_HOME/Crampet` on Linux and `%APPDATA%\Crampet` on Windows
/// (ADR-0018). Nothing is created until it's written to. `STORAGE_FAILED` when there's no home
/// folder to put it in.
pub fn default_location() -> Result<PathBuf, CrampetError> {
    location(std::env::var_os(STORE_VARIABLE).as_deref())
}

/// The store for an override's value (`CRAMPET_STORE`), or the OS's default without one.
pub fn location(overridden: Option<&OsStr>) -> Result<PathBuf, CrampetError> {
    if let Some(overridden) = overridden.filter(|value| !value.is_empty()) {
        return Ok(PathBuf::from(overridden));
    }
    let base = BaseDirs::new().ok_or_else(|| {
        CrampetError::new(
            Code::StorageFailed,
            "There's no home folder to keep Crampet's store in",
        )
        .with_hint(format!("Set {STORE_VARIABLE} to the folder to use"))
    })?;
    Ok(base.data_dir().join("Crampet"))
}
