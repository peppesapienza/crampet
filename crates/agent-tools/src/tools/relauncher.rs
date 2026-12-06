use std::collections::HashMap;
use std::fmt;
use std::path::PathBuf;
use std::sync::Arc;

use async_trait::async_trait;
use crampet_device::{DeviceId, DeviceLifecycle};
use crampet_primitives::CrampetError;

/// What `relaunch` needs from the host: the app's launch is the engine's (it knows the build,
/// the device and the launch arguments), not the tool layer's.
#[async_trait]
pub trait AppRelauncher: Send + Sync {
    /// Terminates the app and launches it again; with `clear_state`, reinstalled first so it
    /// starts with no data.
    async fn relaunch(&self, clear_state: bool) -> Result<(), CrampetError>;
}

/// An `AppRelauncher` on a device's lifecycle: launches the app again the way a run does, with
/// the same arguments and environment, after a reinstall for `clear_state`.
pub struct LifecycleRelauncher {
    lifecycle: Arc<dyn DeviceLifecycle>,
    device: DeviceId,
    app_id: String,
    /// What a reinstall installs: the app's `.app` bundle on iOS.
    build: PathBuf,
    /// Passed to the app on every launch.
    arguments: Vec<String>,
    environment: HashMap<String, String>,
}

impl fmt::Debug for LifecycleRelauncher {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        // The environment may hold secrets.
        f.debug_struct("LifecycleRelauncher")
            .field("device", &self.device)
            .field("app_id", &self.app_id)
            .field("build", &self.build)
            .finish_non_exhaustive()
    }
}

impl LifecycleRelauncher {
    pub fn new(
        lifecycle: Arc<dyn DeviceLifecycle>,
        device: DeviceId,
        app_id: impl Into<String>,
        build: impl Into<PathBuf>,
        arguments: Vec<String>,
        environment: HashMap<String, String>,
    ) -> Self {
        Self {
            lifecycle,
            device,
            app_id: app_id.into(),
            build: build.into(),
            arguments,
            environment,
        }
    }
}

#[async_trait]
impl AppRelauncher for LifecycleRelauncher {
    async fn relaunch(&self, clear_state: bool) -> Result<(), CrampetError> {
        if clear_state {
            self.lifecycle
                .reinstall(&self.app_id, &self.build, &self.device)
                .await?;
        }
        self.lifecycle
            .launch(
                &self.app_id,
                &self.device,
                &self.arguments,
                &self.environment,
            )
            .await
    }
}
