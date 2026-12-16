//! `CrampetDriver` on the host: its build and cache, where its sources are, and launching and
//! supervising it on a simulator.

mod build;
mod launcher;
mod process;
mod products;
mod sources;

pub use build::{DriverBuild, DriverBuildProduct};
pub use launcher::XcuiTestDriverLauncher;
pub use process::{DriverProcess, DriverProcessState};
pub use products::{BuiltWith, DriverProducts};
pub use sources::{DriverSources, SourcesOrigin};

/// What tells `CrampetDriver`'s `xcodebuild` from anyone else's.
pub(crate) const SERVE_TEST: &str =
    "-only-testing:CrampetDriverUITests/CrampetDriverUITests/testServe";

#[cfg(test)]
mod tests;
