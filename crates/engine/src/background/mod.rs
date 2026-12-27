//! The background service that keeps drivers between `crampet` commands (ADR-0020): `serve` runs in
//! its process, `client` is what a command does with it. It owns drivers, never runs.

mod client;
mod files;
mod protocol;
mod serve;

use std::path::{Path, PathBuf};
use std::time::Duration;

use crampet_device::DeviceId;
use crampet_primitives::CrampetError;
use serde::{Deserialize, Serialize};

pub(crate) use client::{Background, Lease};

use crate::{Engine, EngineConfiguration};

/// What the service is doing.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BackgroundStatus {
    pub pid: u32,
    /// How many commands are using a simulator through it.
    pub in_use: usize,
    pub kept: Vec<KeptDriver>,
}

/// A driver nothing is using, kept for the next command.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct KeptDriver {
    pub device: DeviceId,
    /// When it stops, unless a command uses it before.
    pub stops_in: Duration,
}

impl Engine {
    /// What the background service of this store is doing; `None` when it isn't running.
    pub async fn background_status(&self) -> Option<BackgroundStatus> {
        client::status(self.configuration()).await
    }

    /// Has the background service stop its drivers and end, once the commands using it are done.
    /// Says what it was doing; `None` when it isn't running.
    pub async fn stop_background(&self) -> Option<BackgroundStatus> {
        client::stop(self.configuration()).await
    }

    /// Whether a run or a device session of this engine's had to start the service.
    pub fn started_background(&self) -> bool {
        self.background().is_some_and(Background::has_started)
    }

    /// Is the background service, until nothing needs it or `ended` is done. Returns at once when
    /// this store has one already.
    pub async fn serve_background(
        &self,
        ended: impl Future<Output = ()>,
    ) -> Result<(), CrampetError> {
        serve::serve(self, ended).await
    }
}

/// Which `crampet` this is: a service started by another build, or for another Xcode, may start
/// drivers differently.
fn identity(executable: &Path, configuration: &EngineConfiguration) -> String {
    let changed = std::fs::metadata(executable).and_then(|data| Ok((data.len(), data.modified()?)));
    let xcode = configuration.environment.get("DEVELOPER_DIR");
    format!("{} {changed:?} {xcode:?}", env!("CARGO_PKG_VERSION"))
}

fn folder(configuration: &EngineConfiguration) -> PathBuf {
    configuration.store.join("background")
}
