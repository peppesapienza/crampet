use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use async_trait::async_trait;
use crampet_device::{DeviceId, DriverLauncher, LaunchedDriver, UIDriver};
use crampet_primitives::{CrampetError, SecretRedaction};

use super::{
    DriverBuild, DriverConnection, DriverConnector, DriverProcess, DriverProcessState,
    DriverSources,
};

/// The `DriverLauncher` port on `CrampetDriver`: an install's built products, or `DriverBuild`
/// from sources into `cache_root`, then `DriverProcess` on the device, talked to through the
/// connector's `UIDriver`.
#[derive(Debug, Clone)]
pub struct XcuiTestDriverLauncher {
    pub cache_root: PathBuf,
    /// Only `CRAMPET_DRIVER_SOURCES` of the environment it's given, which may hold secrets: a
    /// run uses the driver `doctor` reports.
    sources_override: HashMap<String, String>,
    connector: Arc<dyn DriverConnector>,
}

impl XcuiTestDriverLauncher {
    pub fn new(
        cache_root: impl Into<PathBuf>,
        environment: &HashMap<String, String>,
        connector: Arc<dyn DriverConnector>,
    ) -> Self {
        Self {
            cache_root: cache_root.into(),
            sources_override: environment
                .iter()
                .filter(|(key, _)| key.as_str() == DriverSources::VARIABLE)
                .map(|(key, value)| (key.clone(), value.clone()))
                .collect(),
            connector,
        }
    }
}

#[async_trait]
impl DriverLauncher for XcuiTestDriverLauncher {
    async fn build(&self) -> Result<PathBuf, CrampetError> {
        let sources = DriverSources::locate_current(&self.sources_override)?;
        if let Some(products) = sources.products {
            return Ok(products.xctestrun);
        }
        let build = DriverBuild::new(sources.root).with_cache_root(&self.cache_root);
        Ok(build.build(None).await?.xctestrun)
    }

    async fn start(
        &self,
        driver: &Path,
        device: &DeviceId,
        log: &Path,
        redaction: &SecretRedaction,
    ) -> Result<Box<dyn LaunchedDriver>, CrampetError> {
        let process = Arc::new(
            DriverProcess::new(driver, device.clone(), log, self.connector.clone())
                .redacting(redaction.clone()),
        );
        match process.start().await {
            Ok(connection) => Ok(Box::new(Launched {
                process,
                connection,
            })),
            Err(error) => {
                process.stop().await;
                Err(error)
            }
        }
    }
}

#[derive(Debug)]
struct Launched {
    process: Arc<DriverProcess>,
    connection: Arc<dyn DriverConnection>,
}

#[async_trait]
impl LaunchedDriver for Launched {
    fn ui(&self) -> Arc<dyn UIDriver> {
        self.connection.ui()
    }

    async fn has_exited(&self) -> bool {
        matches!(self.process.state(), DriverProcessState::Exited(_))
    }

    async fn stop(&self) {
        self.process.stop().await;
    }
}
