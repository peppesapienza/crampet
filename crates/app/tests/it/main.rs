//! The crate's integration tests, in one binary: each one more is another link.

mod adapters;
mod cancellation;
#[path = "../../../engine/tests/support/mod.rs"]
mod engine_support;
mod quick_look;
mod quit;
mod stored;
#[path = "../support/mod.rs"]
mod support;
mod window;
