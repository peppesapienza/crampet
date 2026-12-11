//! The crate's only `unsafe`: a file control rusqlite doesn't wrap. The workspace denies
//! `unsafe_code`; this module alone allows it, as `crampet-processes`' does (#294 leaves the
//! owner to confirm the scope).
#![allow(unsafe_code, reason = "one of the FFI modules D78 allows `unsafe` in")]

use std::ffi::c_int;

use rusqlite::{Connection, ffi};

/// Keeps `-wal` and `-shm` when the last connection closes, as Apple's SQLite, which the Swift
/// build's GRDB uses, does by default. Bundled SQLite deletes them, and a reader that opens the
/// index read-only (`crampet-parity`, `sqlite3 -readonly`) then can't create `-shm`: it fails
/// with `SQLITE_CANTOPEN`.
pub(super) fn persist_wal(connection: &Connection) -> rusqlite::Result<()> {
    let mut persist: c_int = 1;
    // SAFETY: `handle()` is the open connection's `sqlite3*`, valid while `connection` is
    // borrowed, and nothing else uses it during the call. `c"main"` is NUL-terminated and
    // static. `SQLITE_FCNTL_PERSIST_WAL` reads and writes one `int` through the pointer, which
    // points at `persist` and outlives the call.
    let code = unsafe {
        ffi::sqlite3_file_control(
            connection.handle(),
            c"main".as_ptr(),
            ffi::SQLITE_FCNTL_PERSIST_WAL,
            (&raw mut persist).cast(),
        )
    };
    if code == ffi::SQLITE_OK {
        Ok(())
    } else {
        Err(rusqlite::Error::SqliteFailure(ffi::Error::new(code), None))
    }
}
