use std::path::{Path, PathBuf};
use std::sync::Arc;

use async_trait::async_trait;
use crampet_primitives::{CrampetError, SecretRedaction};

use crate::{DeviceClaim, DeviceId, UiDriver};

/// Builds a platform's UI driver and starts it on a device: how a session gets its `UiDriver`.
/// iOS: `XCUITestDriverLauncher` (`CrampetDriver`).
#[async_trait]
pub trait DriverLauncher: Send + Sync {
    /// Builds the driver unless it's up to date; returns what `start` launches.
    async fn build(&self) -> Result<PathBuf, CrampetError>;

    /// Starts the driver built at `driver` on `device`, writing its output to `log` with
    /// `redaction`'s secrets shown as `${secrets.NAME}` (`XCTest` logs what it types); returns once
    /// it answers. `claim` is held until the driver has stopped, however that comes about.
    async fn start(
        &self,
        driver: &Path,
        device: &DeviceId,
        claim: Arc<dyn DeviceClaim>,
        log: &Path,
        redaction: &SecretRedaction,
    ) -> Result<Box<dyn LaunchedDriver>, CrampetError>;
}

/// A driver started on a device.
#[async_trait]
pub trait LaunchedDriver: Send + Sync {
    fn ui(&self) -> Arc<dyn UiDriver>;

    /// Whether it exited without being asked to.
    async fn has_exited(&self) -> bool;

    /// Whether it can serve another session: it's running and answers within 2 s.
    async fn answers(&self) -> bool;

    /// Writes its output to `log` from now on, as `DriverLauncher::start` does, still hiding the
    /// secrets of the sessions before; `None` drops it, between two sessions.
    fn log_to(&self, log: Option<(&Path, &SecretRedaction)>) -> Result<(), CrampetError>;

    /// Stops it and the processes it started, escalating to a kill; returns once they've exited.
    async fn stop(&self);
}
