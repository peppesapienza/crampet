//! `Engine+Adapters.swift`: the adapters Engine's use cases reach the platform through.

use std::collections::HashMap;
use std::fmt;
use std::sync::Arc;

use crampet_device::{DeviceLifecycle, DriverLauncher};
use crampet_primitives::error::Code;
use crampet_primitives::{CrampetError, Keyword, Platform};
use crampet_projects::{BuildStrategy, XcodeProjectReader};

use crate::EngineConfiguration;

/// What builds, boots and drives apps, per platform (ADR-0008), and what reads Xcode projects.
/// The app and the CLI get the real ones from `Adapters::live`; tests pass fakes. The agents'
/// stores (API keys, agent secrets, the login shell) join them with authoring (M6).
#[derive(Clone)]
pub struct Adapters {
    platforms: HashMap<Platform, PlatformAdapters>,
    pub xcode: Arc<dyn XcodeProjectReader>,
}

/// One platform's adapters: its build tool, its devices and its UI driver.
#[derive(Clone)]
pub struct PlatformAdapters {
    pub builds: Arc<dyn BuildStrategy>,
    pub devices: Arc<dyn DeviceLifecycle>,
    pub drivers: Arc<dyn DriverLauncher>,
}

impl PlatformAdapters {
    pub fn new(
        builds: impl BuildStrategy + 'static,
        devices: impl DeviceLifecycle + 'static,
        drivers: impl DriverLauncher + 'static,
    ) -> Self {
        Self {
            builds: Arc::new(builds),
            devices: Arc::new(devices),
            drivers: Arc::new(drivers),
        }
    }
}

impl Adapters {
    /// iOS's adapters, the only platform v1 runs.
    pub fn ios(ios: PlatformAdapters, xcode: impl XcodeProjectReader + 'static) -> Self {
        Self {
            platforms: HashMap::from([(Platform::Ios, ios)]),
            xcode: Arc::new(xcode),
        }
    }

    /// No platform at all: a host that runs no app Crampet tests (iOS needs a Mac).
    pub fn none(xcode: impl XcodeProjectReader + 'static) -> Self {
        Self {
            platforms: HashMap::new(),
            xcode: Arc::new(xcode),
        }
    }

    /// The real adapters for this host, building into the configuration's store.
    pub fn live(configuration: &EngineConfiguration) -> Self {
        crate::live::adapters(configuration)
    }

    /// Fails with `UNSUPPORTED` for a platform Crampet can't run apps on, here: iOS on a host
    /// that isn't a Mac (D73), or a platform it doesn't run yet.
    pub fn on(&self, platform: Platform) -> Result<&PlatformAdapters, CrampetError> {
        if let Some(adapters) = self.platforms.get(&platform) {
            return Ok(adapters);
        }
        if platform == Platform::Ios && !cfg!(target_os = "macos") {
            return Err(ios_needs_a_mac());
        }
        let error = CrampetError::new(
            Code::Unsupported,
            format!("Crampet can't run {} apps yet", platform.as_str()),
        );
        let runs: Vec<&str> = self.platforms.keys().map(|p| p.as_str()).collect();
        Err(if runs.is_empty() {
            error
        } else {
            let mut runs = runs;
            runs.sort_unstable();
            error.with_hint(format!("It runs {}", runs.join(", ")))
        })
    }
}

/// What a use case that needs Xcode or a simulator says on Linux and Windows (D73).
pub fn ios_needs_a_mac() -> CrampetError {
    CrampetError::new(Code::Unsupported, "iOS apps need a Mac").with_hint(
        "Crampet builds and runs iOS apps with Xcode and its simulators, which only run on macOS",
    )
}

impl fmt::Debug for Adapters {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Adapters")
            .field("platforms", &self.platforms.keys().collect::<Vec<_>>())
            .finish_non_exhaustive()
    }
}

impl fmt::Debug for PlatformAdapters {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("PlatformAdapters").finish_non_exhaustive()
    }
}
