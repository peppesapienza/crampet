//! `CRAMPET_LOG=<level>`: the engine's log, and each error with where it was made and its
//! causes, on stderr. Off unless asked, so what a command prints stays the baseline's
//! (`contracts/baseline/cli`).

use std::io;

use tracing::level_filters::LevelFilter;

pub const VARIABLE: &str = "CRAMPET_LOG";

/// The level `value` names: `off`, `error`, `warn`, `info`, `debug` or `trace`, in any case.
pub fn level(value: &str) -> Option<LevelFilter> {
    value.trim().parse().ok()
}

/// Starts logging to stderr at the level `CRAMPET_LOG` names. Unset or empty, nothing is
/// logged; a value that isn't a level says so and logs nothing.
pub fn init() {
    let value = std::env::var(VARIABLE).unwrap_or_default();
    if value.is_empty() {
        return;
    }
    let Some(level) = level(&value) else {
        eprintln!(
            "warning: {VARIABLE}={value} isn't a level (off, error, warn, info, debug, trace); \
             nothing is logged"
        );
        return;
    };
    tracing_subscriber::fmt()
        .with_writer(io::stderr)
        .with_target(false)
        .with_max_level(level)
        .init();
}
