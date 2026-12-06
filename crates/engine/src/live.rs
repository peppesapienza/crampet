//! The real adapters, picked per host (D73): iOS's, from `crampet-device-ios`, only on macOS.

use std::path::Path;

use async_trait::async_trait;
use crampet_device::DeviceInfo;
use crampet_primitives::CrampetError;
use crampet_primitives::error::Code;
#[cfg(not(target_os = "macos"))]
use crampet_projects::config::Container;
#[cfg(not(target_os = "macos"))]
use crampet_projects::{XcodeApp, XcodeProjectReader};

use crate::EngineConfiguration;
use crate::adapters::Adapters;
#[cfg(not(target_os = "macos"))]
use crate::adapters::ios_needs_a_mac;
use crate::doctor::{BuiltWith, ClaudeCodeInstall, DriverSources, WorkingSignIn, Xcode};

/// `Adapters.live`: builds into the store's `builds/`, and the driver cache runs and `doctor`
/// share (D55).
#[cfg(target_os = "macos")]
pub(crate) fn adapters(configuration: &EngineConfiguration) -> Adapters {
    use crampet_device_ios::{
        SimctlLifecycle, XcodeBuildStrategy, XcodebuildProjectReader, XcuiTestDriverLauncher,
    };
    use crampet_processes::ProcessRunner;

    use crate::adapters::PlatformAdapters;

    let environment = configuration.environment.clone().into_iter().collect();
    Adapters::ios(
        PlatformAdapters::new(
            XcodeBuildStrategy::new(configuration.builds(), ProcessRunner::default()),
            SimctlLifecycle::default(),
            XcuiTestDriverLauncher::new(configuration.driver_cache(), &environment),
        ),
        XcodebuildProjectReader::default(),
    )
}

#[cfg(not(target_os = "macos"))]
pub(crate) fn adapters(_configuration: &EngineConfiguration) -> Adapters {
    Adapters::none(NoXcode)
}

/// Linux and Windows: Xcode projects can be found but not read (D73).
#[cfg(not(target_os = "macos"))]
#[derive(Debug, Clone, Copy)]
struct NoXcode;

#[cfg(not(target_os = "macos"))]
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

/// `doctor`'s probe of this machine: Xcode, the simulators and the driver through device-ios on
/// macOS, and iOS needs a Mac elsewhere (D73). `claude` waits for the agents (M6).
pub(crate) struct HostProbe {
    #[cfg_attr(
        not(target_os = "macos"),
        allow(dead_code, reason = "only macOS has a driver to locate")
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

#[cfg(target_os = "macos")]
mod ios {
    use std::collections::HashMap;
    use std::path::Path;

    use crampet_device::DeviceInfo;
    use crampet_device_ios::{DriverBuild, DriverProducts, SimctlLifecycle, SourcesOrigin};
    use crampet_primitives::CrampetError;
    use crampet_processes::ProcessRunner;

    use crate::doctor::{BuiltWith, DriverSources, Origin, Xcode};

    pub(super) async fn xcode() -> Result<Xcode, CrampetError> {
        let xcode = crampet_device_ios::Xcode::current(&ProcessRunner::default()).await?;
        Ok(Xcode {
            developer_directory: xcode.developer_directory,
            version: xcode.version,
            build_version: xcode.build_version,
        })
    }

    pub(super) async fn simulators() -> Result<Vec<DeviceInfo>, CrampetError> {
        crampet_device_ios::available(&SimctlLifecycle::default()).await
    }

    pub(super) fn driver_location(
        environment: &HashMap<String, String>,
    ) -> Result<DriverSources, CrampetError> {
        let sources = crampet_device_ios::DriverSources::locate_current(environment)?;
        Ok(DriverSources {
            root: sources.root,
            origin: match sources.origin {
                SourcesOrigin::Environment => Origin::Environment,
                SourcesOrigin::Share => Origin::Share,
                SourcesOrigin::AppResources => Origin::AppResources,
                SourcesOrigin::Checkout => Origin::Checkout,
            },
            products: sources.products.map(|products| products.xctestrun),
        })
    }

    pub(super) async fn build_driver(
        sources: &DriverSources,
        xcode: &Xcode,
        cache: &Path,
    ) -> Result<bool, CrampetError> {
        let xcode = crampet_device_ios::Xcode::new(
            &xcode.developer_directory,
            &xcode.version,
            &xcode.build_version,
        );
        Ok(DriverBuild::new(&sources.root)
            .with_cache_root(cache)
            .build(Some(&xcode))
            .await?
            .was_cached)
    }

    pub(super) fn xcode_that_built(products: &Path) -> Result<BuiltWith, CrampetError> {
        let built = DriverProducts::new(products).built_with()?;
        Ok(BuiltWith {
            version: built.version,
            build_version: built.build_version,
        })
    }
}

#[cfg(target_os = "macos")]
#[async_trait]
impl crate::doctor::DoctorProbe for HostProbe {
    async fn xcode(&self) -> Result<Xcode, CrampetError> {
        ios::xcode().await
    }

    async fn simulators(&self) -> Result<Vec<DeviceInfo>, CrampetError> {
        ios::simulators().await
    }

    fn driver_location(&self) -> Result<DriverSources, CrampetError> {
        let environment = self.configuration.environment.clone().into_iter().collect();
        ios::driver_location(&environment)
    }

    async fn build_driver(
        &self,
        sources: &DriverSources,
        xcode: &Xcode,
    ) -> Result<bool, CrampetError> {
        ios::build_driver(sources, xcode, &self.configuration.driver_cache()).await
    }

    fn xcode_that_built(&self, products: &Path) -> Result<BuiltWith, CrampetError> {
        ios::xcode_that_built(products)
    }

    async fn claude_code(&self) -> Result<ClaudeCodeInstall, CrampetError> {
        Err(agents_pending())
    }

    async fn check_sign_in(&self) -> Result<WorkingSignIn, CrampetError> {
        Err(agents_pending())
    }
}

#[cfg(not(target_os = "macos"))]
#[async_trait]
impl crate::doctor::DoctorProbe for HostProbe {
    async fn xcode(&self) -> Result<Xcode, CrampetError> {
        Err(ios_needs_a_mac())
    }

    async fn simulators(&self) -> Result<Vec<DeviceInfo>, CrampetError> {
        Err(ios_needs_a_mac())
    }

    fn driver_location(&self) -> Result<DriverSources, CrampetError> {
        Err(ios_needs_a_mac())
    }

    async fn build_driver(
        &self,
        _sources: &DriverSources,
        _xcode: &Xcode,
    ) -> Result<bool, CrampetError> {
        Err(ios_needs_a_mac())
    }

    fn xcode_that_built(&self, _products: &Path) -> Result<BuiltWith, CrampetError> {
        Err(ios_needs_a_mac())
    }

    async fn claude_code(&self) -> Result<ClaudeCodeInstall, CrampetError> {
        Err(agents_pending())
    }

    async fn check_sign_in(&self) -> Result<WorkingSignIn, CrampetError> {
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
