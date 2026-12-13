//! `CRAMPET_LOG=<level>`: the engine's log, and each error with where it was made and its
//! causes, on stderr. Off unless asked, so what a command prints stays the baseline's
//! (`contracts/baseline/cli`).

use std::io;

use tracing::level_filters::LevelFilter;
use tracing_subscriber::Layer;
use tracing_subscriber::filter::Targets;
use tracing_subscriber::layer::SubscriberExt;
use tracing_subscriber::util::SubscriberInitExt;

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
    let layer = tracing_subscriber::fmt::layer()
        .with_writer(io::stderr)
        .with_target(false);
    tracing_subscriber::registry()
        .with(layer.with_filter(crampet_only(level)))
        .init();
}

/// Crampet's own crates at `level`: a library's debug lines (reqwest's connections) drown ours.
pub fn crampet_only(level: LevelFilter) -> Targets {
    Targets::new().with_target("crampet", level)
}
