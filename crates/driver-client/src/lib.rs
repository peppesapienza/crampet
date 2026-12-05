//! The host's side of the `/v1` driver API (docs/08-interfaces.md §1), shared by the iOS and
//! Android device adapters (#169, 13 §4): `DriverClient` sends commands, `HttpUIDriver` is
//! crampet-device's `UIDriver` over it, and a platform's `SnapshotRules` normalise its snapshots.
//! `contracts/driver/` is the contract both drivers answer to.

mod client;
pub mod ios;
pub mod normalization;
mod ui_driver;

pub use client::DriverClient;
pub use ios::IosRules;
pub use normalization::{Enclosing, SnapshotRules};
pub use ui_driver::HttpUIDriver;
