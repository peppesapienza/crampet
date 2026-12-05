//! The real adapters, picked per host (D73): iOS's only on macOS.
//!
//! Until `crampet-device-ios` (#297) lands, macOS gets placeholders that fail with `UNSUPPORTED`
//! when used, so every check a use case makes before it reaches the platform (the project, the
//! flows, the environment) still runs as in the Swift build.

use std::collections::HashMap;
use std::path::{Path, PathBuf};

use async_trait::async_trait;
use crampet_device::{
    CrashReport, DeviceId, DeviceInfo, DeviceLifecycle, DeviceRecording, DeviceSettings,
    DeviceSpec, DriverLauncher, LaunchedDriver, LogLine,
};
use crampet_primitives::error::Code;
use crampet_primitives::{CrampetError, Permission, ProjectId, SecretRedaction, permission};
use crampet_projects::config::Container;
use crampet_projects::{AppTarget, Build, BuildStrategy, XcodeApp, XcodeProjectReader};

use crate::EngineConfiguration;
use crate::adapters::{Adapters, PlatformAdapters, ios_needs_a_mac};

pub(crate) fn adapters(_configuration: &EngineConfiguration) -> Adapters {
    if cfg!(target_os = "macos") {
        Adapters::ios(PlatformAdapters::new(Pending, Pending, Pending), Pending)
    } else {
        Adapters::none(NoXcode)
    }
}

/// An iOS adapter the Rust build doesn't have yet.
#[derive(Debug, Clone, Copy)]
struct Pending;

fn pending<T>() -> Result<T, CrampetError> {
    Err(CrampetError::new(
        Code::Unsupported,
        "Xcode and the simulators aren't ported to the Rust build yet",
    )
    .with_hint("Use the Swift crampet until crampet-device-ios lands (#297)"))
}

#[async_trait]
impl BuildStrategy for Pending {
    async fn build(
        &self,
        _target: &AppTarget,
        _project: &ProjectId,
        _root: &Path,
        _force: bool,
    ) -> Result<Build, CrampetError> {
        pending()
    }
}

#[async_trait]
impl XcodeProjectReader for Pending {
    async fn schemes(
        &self,
        _container: &Container,
        _root: &Path,
    ) -> Result<Vec<String>, CrampetError> {
        pending()
    }

    async fn apps(
        &self,
        _scheme: &str,
        _container: &Container,
        _root: &Path,
    ) -> Result<Vec<XcodeApp>, CrampetError> {
        pending()
    }
}

#[async_trait]
impl DriverLauncher for Pending {
    async fn build(&self) -> Result<PathBuf, CrampetError> {
        pending()
    }

    async fn start(
        &self,
        _driver: &Path,
        _device: &DeviceId,
        _log: &Path,
        _redaction: &SecretRedaction,
    ) -> Result<Box<dyn LaunchedDriver>, CrampetError> {
        pending()
    }
}

#[async_trait]
impl DeviceLifecycle for Pending {
    async fn list(&self) -> Result<Vec<DeviceInfo>, CrampetError> {
        pending()
    }

    async fn boot(&self, _spec: &DeviceSpec) -> Result<DeviceInfo, CrampetError> {
        pending()
    }

    async fn delete_created(&self) -> Result<Vec<DeviceInfo>, CrampetError> {
        pending()
    }

    async fn shutdown(&self, _id: &DeviceId) -> Result<(), CrampetError> {
        pending()
    }

    async fn install(&self, _artifact: &Path, _id: &DeviceId) -> Result<(), CrampetError> {
        pending()
    }

    async fn uninstall(&self, _app_id: &str, _id: &DeviceId) -> Result<(), CrampetError> {
        pending()
    }

    async fn launch(
        &self,
        _app_id: &str,
        _id: &DeviceId,
        _arguments: &[String],
        _environment: &HashMap<String, String>,
    ) -> Result<(), CrampetError> {
        pending()
    }

    async fn terminate(&self, _app_id: &str, _id: &DeviceId) -> Result<(), CrampetError> {
        pending()
    }

    async fn open_url(&self, _url: &str, _id: &DeviceId) -> Result<(), CrampetError> {
        pending()
    }

    async fn screenshot(&self, _id: &DeviceId) -> Result<Vec<u8>, CrampetError> {
        pending()
    }

    async fn prepare(
        &self,
        _id: &DeviceId,
        _settings: &DeviceSettings,
    ) -> Result<(), CrampetError> {
        pending()
    }

    async fn set_permission(
        &self,
        _permission: Permission,
        _state: permission::State,
        _app_id: &str,
        _id: &DeviceId,
    ) -> Result<(), CrampetError> {
        pending()
    }

    async fn start_video(
        &self,
        _id: &DeviceId,
        _file: &Path,
    ) -> Result<Box<dyn DeviceRecording>, CrampetError> {
        pending()
    }

    async fn app_logs(
        &self,
        _app_id: &str,
        _id: &DeviceId,
        _since: std::time::SystemTime,
    ) -> Result<Vec<LogLine>, CrampetError> {
        pending()
    }

    async fn crash_reports(
        &self,
        _app_id: &str,
        _id: &DeviceId,
        _since: std::time::SystemTime,
    ) -> Result<Vec<CrashReport>, CrampetError> {
        pending()
    }

    async fn crash_report(
        &self,
        _app_id: &str,
        _id: &DeviceId,
        _since: std::time::SystemTime,
    ) -> Result<Option<CrashReport>, CrampetError> {
        pending()
    }
}

/// Linux and Windows: Xcode projects can be found but not read (D73).
#[derive(Debug, Clone, Copy)]
struct NoXcode;

#[async_trait]
impl XcodeProjectReader for NoXcode {
    async fn schemes(
        &self,
        _container: &Container,
        _root: &Path,
    ) -> Result<Vec<String>, CrampetError> {
        Err(ios_needs_a_mac())
    }

    async fn apps(
        &self,
        _scheme: &str,
        _container: &Container,
        _root: &Path,
    ) -> Result<Vec<XcodeApp>, CrampetError> {
        Err(ios_needs_a_mac())
    }
}

/// `doctor`'s probe of this machine. On macOS, Xcode, the simulators and the driver wait for
/// device-ios (#297) and `claude` for agents (M6); elsewhere iOS needs a Mac (D73).
pub(crate) struct HostProbe {
    #[allow(
        dead_code,
        reason = "the driver cache and environment the ported probe will use"
    )]
    configuration: EngineConfiguration,
}

impl HostProbe {
    pub(crate) fn new(configuration: &EngineConfiguration) -> Self {
        Self {
            configuration: configuration.clone(),
        }
    }
}

fn ios_unavailable<T>() -> Result<T, CrampetError> {
    if cfg!(target_os = "macos") {
        pending()
    } else {
        Err(ios_needs_a_mac())
    }
}

#[async_trait]
impl crate::doctor::DoctorProbe for HostProbe {
    async fn xcode(&self) -> Result<crate::doctor::Xcode, CrampetError> {
        ios_unavailable()
    }

    async fn simulators(&self) -> Result<Vec<DeviceInfo>, CrampetError> {
        ios_unavailable()
    }

    fn driver_location(&self) -> Result<crate::doctor::DriverSources, CrampetError> {
        ios_unavailable()
    }

    async fn build_driver(
        &self,
        _sources: &crate::doctor::DriverSources,
        _xcode: &crate::doctor::Xcode,
    ) -> Result<bool, CrampetError> {
        ios_unavailable()
    }

    fn xcode_that_built(&self, _products: &Path) -> Result<crate::doctor::BuiltWith, CrampetError> {
        ios_unavailable()
    }

    async fn claude_code(&self) -> Result<crate::doctor::ClaudeCodeInstall, CrampetError> {
        Err(agents_pending())
    }

    async fn check_sign_in(&self) -> Result<crate::doctor::WorkingSignIn, CrampetError> {
        Err(agents_pending())
    }
}

fn agents_pending() -> CrampetError {
    CrampetError::new(
        Code::AgentBackendUnavailable,
        "Claude Code isn't ported to the Rust build yet",
    )
    .with_hint("Use the Swift crampet until crampet-agents lands (M6)")
}
