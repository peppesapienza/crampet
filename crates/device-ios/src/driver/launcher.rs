use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use async_trait::async_trait;
use crampet_device::{
    DeviceClaim, DeviceId, DriverAddress, DriverLauncher, LaunchedDriver, UiDriver,
};
use crampet_driver_client::{DriverClient, HttpUiDriver};
use crampet_primitives::{CrampetError, SecretRedaction};

use super::{DriverBuild, DriverProcess, DriverProcessState, DriverSources};
use crate::IosRules;

/// The `DriverLauncher` port on `CrampetDriver`: an install's built products, or `DriverBuild`
/// from sources into `cache_root`, then `DriverProcess` on the device, talked to through
/// `HttpUiDriver` with iOS's snapshot rules.
#[derive(Debug, Clone)]
pub struct XcuiTestDriverLauncher {
    pub cache_root: PathBuf,
    /// Only `CRAMPET_DRIVER_SOURCES` of the environment it's given, which may hold secrets: a
    /// run uses the driver `doctor` reports.
    pub(crate) sources_override: HashMap<String, String>,
}

impl Default for XcuiTestDriverLauncher {
    fn default() -> Self {
        Self::new(
            DriverBuild::default_cache_root(),
            &std::env::vars().collect(),
        )
    }
}

impl XcuiTestDriverLauncher {
    pub fn new(cache_root: impl Into<PathBuf>, environment: &HashMap<String, String>) -> Self {
        Self {
            cache_root: cache_root.into(),
            sources_override: environment
                .iter()
                .filter(|(key, _)| key.as_str() == DriverSources::VARIABLE)
                .map(|(key, value)| (key.clone(), value.clone()))
                .collect(),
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
        claim: Arc<dyn DeviceClaim>,
        log: &Path,
        redaction: &SecretRedaction,
    ) -> Result<Box<dyn LaunchedDriver>, CrampetError> {
        let process = Arc::new(
            DriverProcess::new(driver, device.clone(), log)
                .redacting(redaction.clone())
                .claiming(claim),
        );
        match process.start().await {
            Ok(Some(client)) => Ok(Box::new(Launched {
                process,
                ui: Arc::new(HttpUiDriver::new(client, IosRules)),
            })),
            // Cancelling this launch is dropping it: the process is this call's until it returns.
            Ok(None) => unreachable!("nothing else can stop the process before it's launched"),
            Err(error) => {
                process.stop().await;
                Err(error)
            }
        }
    }

    fn connect(&self, address: &DriverAddress) -> Arc<dyn UiDriver> {
        let client = DriverClient::on_port(address.port, Some(address.token.expose().clone()));
        Arc::new(HttpUiDriver::new(client, IosRules))
    }
}

#[derive(Debug)]
struct Launched {
    process: Arc<DriverProcess>,
    ui: Arc<HttpUiDriver>,
}

#[async_trait]
impl LaunchedDriver for Launched {
    fn ui(&self) -> Arc<dyn UiDriver> {
        self.ui.clone()
    }

    fn address(&self) -> Option<DriverAddress> {
        self.process.address()
    }

    async fn has_exited(&self) -> bool {
        matches!(self.process.state(), DriverProcessState::Exited(_))
    }

    async fn answers(&self) -> bool {
        self.process.answers().await
    }

    fn log_to(&self, log: Option<(&Path, &SecretRedaction)>) -> Result<(), CrampetError> {
        self.process.log_to(log)
    }

    async fn stop(&self) {
        self.process.stop().await;
    }
}
