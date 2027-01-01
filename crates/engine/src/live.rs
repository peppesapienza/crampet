//! The real adapters, picked per host (D73): iOS's, from `crampet-device-ios`, only on macOS.

use std::path::Path;
use std::time::Duration;

use async_trait::async_trait;
use crampet_device::DeviceInfo;
use crampet_primitives::CrampetError;
#[cfg(not(target_os = "macos"))]
use crampet_projects::config::Container;
#[cfg(not(target_os = "macos"))]
use crampet_projects::{XcodeApp, XcodeProjectReader};

use crate::EngineConfiguration;
use crate::adapters::Adapters;
#[cfg(not(target_os = "macos"))]
use crate::adapters::ios_needs_a_mac;
use crate::claude_setup::ClaudeSetup;
use crate::doctor::{BuiltWith, ClaudeCodeInstall, DriverSources, WorkingSignIn, Xcode};
use crate::sign_in::Account;

/// `Adapters.live`: builds into the store's `builds/`, and the driver cache runs and `doctor`
/// share (D55).
#[cfg(target_os = "macos")]
pub(crate) fn adapters(configuration: &EngineConfiguration) -> Adapters {
    use crampet_device_ios::{SimctlLifecycle, XcodeBuildStrategy, XcodebuildProjectReader};
    use crampet_processes::ProcessRunner;

    use crate::adapters::PlatformAdapters;

    with_agent_stores(
        Adapters::ios(
            PlatformAdapters::new(
                XcodeBuildStrategy::new(configuration.builds(), ProcessRunner::default()),
                SimctlLifecycle::default(),
                driver_launcher(configuration),
            ),
            XcodebuildProjectReader::default(),
        ),
        configuration,
    )
}

/// The driver runs use: built into the cache `doctor` checks, from the sources it reports (D55).
#[cfg(target_os = "macos")]
fn driver_launcher(
    configuration: &EngineConfiguration,
) -> crampet_device_ios::XcuiTestDriverLauncher {
    let environment = configuration.environment.clone().into_iter().collect();
    crampet_device_ios::XcuiTestDriverLauncher::new(configuration.driver_cache(), &environment)
}

/// `claude`, the Keychain stores (the same items the Swift build uses) and the login shell
/// agents' variables come from.
fn with_agent_stores(adapters: Adapters, configuration: &EngineConfiguration) -> Adapters {
    adapters.with_claude().with_agent_stores(
        crampet_agents::KeychainApiKeyStore::default(),
        crampet_agents::KeychainAgentSecretStore::default(),
        crampet_agents::LoginShell::with_runner(
            crampet_processes::ProcessRunner::default(),
            configuration.environment.clone(),
        ),
    )
}

#[cfg(not(target_os = "macos"))]
pub(crate) fn adapters(configuration: &EngineConfiguration) -> Adapters {
    with_agent_stores(Adapters::none(NoXcode), configuration)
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
/// macOS, and iOS needs a Mac elsewhere (D73); `claude` as a run would find it, on every host.
pub(crate) struct HostProbe {
    #[cfg_attr(
        not(target_os = "macos"),
        expect(dead_code, reason = "only macOS has a driver to locate")
    )]
    configuration: EngineConfiguration,
    claude: ClaudeSetup,
}

impl HostProbe {
    pub(crate) fn new(configuration: &EngineConfiguration, claude: ClaudeSetup) -> Self {
        Self {
            configuration: configuration.clone(),
            claude,
        }
    }

    async fn claude_code_install(&self) -> Result<ClaudeCodeInstall, CrampetError> {
        let cli = self.claude.cli().await?;
        Ok(ClaudeCodeInstall {
            executable: cli.configuration.executable.clone(),
            version: cli.version().await?,
        })
    }

    async fn working_sign_in(&self) -> Result<WorkingSignIn, CrampetError> {
        let cli = self.claude.cli().await?;
        if let Some(login) = cli.check_authentication(Duration::from_secs(90)).await? {
            return Ok(WorkingSignIn::ClaudeLogin {
                account: Account::from(&login).details(),
                config_directory: cli.configuration.config_directory.clone(),
            });
        }
        Ok(cli
            .configuration
            .authentication
            .cloud_provider()
            .map_or(WorkingSignIn::ApiKey, |provider| {
                WorkingSignIn::CloudProvider(provider.title().to_owned())
            }))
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
        self.claude_code_install().await
    }

    async fn check_sign_in(&self) -> Result<WorkingSignIn, CrampetError> {
        self.working_sign_in().await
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
        self.claude_code_install().await
    }

    async fn check_sign_in(&self) -> Result<WorkingSignIn, CrampetError> {
        self.working_sign_in().await
    }
}

#[cfg(all(test, target_os = "macos"))]
mod tests {
    use std::collections::BTreeMap;
    use std::path::PathBuf;

    use super::{HostProbe, driver_launcher};
    use crate::{Engine, EngineConfiguration};

    /// `DoctorTests.doctorAndRunsShareTheDriverCacheAndSources`. The launcher keeps its
    /// environment to itself: what it kept shows in its `Debug`.
    #[test]
    fn doctor_and_runs_share_the_driver_cache_and_sources() {
        let configuration = EngineConfiguration::new(
            PathBuf::from("/tmp/crampet-store"),
            BTreeMap::from([
                (
                    "CRAMPET_DRIVER_SOURCES".to_owned(),
                    "/src/crampet".to_owned(),
                ),
                ("SECRET_PASSWORD".to_owned(), "hunter2".to_owned()),
            ]),
        );
        let launcher = driver_launcher(&configuration);
        assert_eq!(launcher.cache_root, configuration.driver_cache());
        let kept = format!("{launcher:?}");
        assert!(kept.contains(r#""CRAMPET_DRIVER_SOURCES": "/src/crampet""#));
        assert!(!kept.contains("hunter2"));
        let engine = Engine::new(configuration.clone());
        let probe = HostProbe::new(engine.configuration(), engine.claude_setup());
        assert_eq!(
            probe.configuration.driver_cache(),
            configuration.driver_cache()
        );
        assert_eq!(probe.configuration.environment, configuration.environment);
    }
}
