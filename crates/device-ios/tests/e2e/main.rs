//! The simulator suites, in one binary: each one more is another link. They are ignored, and skip
//! unless `CRAMPET_E2E=1`; nextest runs them one at a time (`.config/nextest.toml`):
//!
//!     CRAMPET_E2E=1 cargo nextest run -p crampet-device-ios --test e2e --run-ignored all
//!
//! - `CRAMPET_E2E_DEVICE_ID`: the simulator's UDID, else an "iPhone 17".
//! - `CRAMPET_E2E_SCENARIO`: only the `one_driver` scenarios whose name has this in it.

#![cfg(target_os = "macos")]

mod agent_tools;
mod alerts;
mod elements;
mod evidence;
mod one_driver;
mod screen_frames;
mod scrolling;
mod support;
