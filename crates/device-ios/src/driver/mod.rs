//! `CrampetDriver` on the host: its build and cache, where its sources are, and launching and
//! supervising it on a simulator.

mod build;
mod launcher;
mod process;
mod products;
mod sources;

use std::fmt::Debug;
use std::sync::Arc;
use std::time::Duration;

use async_trait::async_trait;
use crampet_device::UIDriver;
use crampet_driver_api::HealthInfo;
use crampet_primitives::CrampetError;

pub use build::{DriverBuild, DriverBuildProduct};
pub use launcher::XcuiTestDriverLauncher;
pub use process::{DriverProcess, DriverProcessState};
pub use products::{BuiltWith, DriverProducts};
pub use sources::{DriverSources, SourcesOrigin};

/// A running driver as the host talks to it over `/v1`: what `DriverProcess` asks while it
/// supervises one, and the `UIDriver` a launch hands out. The `/v1` client implements it
/// (driver-client, #169).
#[async_trait]
pub trait DriverConnection: Send + Sync + Debug {
    /// The loopback port it listens on.
    fn port(&self) -> u16;

    /// `GET /v1/health`.
    async fn health(&self, timeout: Duration) -> Result<HealthInfo, CrampetError>;

    /// `POST /v1/shutdown`.
    async fn shutdown(&self, timeout: Duration) -> Result<(), CrampetError>;

    /// The device's UI through this driver.
    fn ui(&self) -> Arc<dyn UIDriver>;
}

/// Makes a `DriverConnection` to a driver on a loopback port with its token.
pub trait DriverConnector: Send + Sync + Debug {
    fn connect(&self, port: u16, token: &str) -> Arc<dyn DriverConnection>;
}

#[cfg(test)]
mod tests;
