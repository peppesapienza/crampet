//! The adapters Engine's use cases reach the platform through.

use std::collections::HashMap;
use std::fmt;
use std::sync::Arc;

use async_trait::async_trait;
use crampet_agents::{
    AgentBackend, AgentSecretStore, ApiKeyStore, ClaudeCodeResult, LoginShellReading, Turn,
};
use crampet_device::{DeviceLifecycle, DriverLauncher, SessionTiming};
use crampet_primitives::error::Code;
use crampet_primitives::{CrampetError, Keyword, Platform};
use crampet_projects::{BuildStrategy, XcodeProjectReader};

use crate::EngineConfiguration;
use crate::HealingAdapters;
use crate::agent_stores::{MemoryKeyStore, NoLoginShell};
use crate::heal_pipeline::live::LiveHealing;

/// What builds, boots and drives apps, per platform (ADR-0008), and what reads Xcode projects.
/// The app and the CLI get the real ones from `Adapters::live`; tests pass fakes. Only `live`
/// starts `claude`: every other constructor's agents fail until given a backend.
#[derive(Clone)]
pub struct Adapters {
    platforms: HashMap<Platform, PlatformAdapters>,
    pub xcode: Arc<dyn XcodeProjectReader>,
    pub api_keys: Arc<dyn ApiKeyStore>,
    pub agent_secrets: Arc<dyn AgentSecretStore>,
    pub login_shell: Arc<dyn LoginShellReading>,
    /// What agents run on; `None` for `claude` as `ClaudeSetup` finds it (`with_claude`).
    pub agents: Option<Arc<dyn AgentBackend>>,
    /// How long device sessions wait for a screen to settle. Tests shorten it: a fake screen that
    /// never changes would take all of it, for each action.
    pub timing: SessionTiming,
    /// A heal session's agents: the live ones, which run on `agents`. Tests script them.
    pub healing: Arc<dyn HealingAdapters>,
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
        Self::on_platforms(HashMap::from([(Platform::Ios, ios)]), xcode)
    }

    /// No platform at all: a host that runs no app Crampet tests (iOS needs a Mac).
    pub fn none(xcode: impl XcodeProjectReader + 'static) -> Self {
        Self::on_platforms(HashMap::new(), xcode)
    }

    /// With the agent stores in memory, no login shell and no agents, so tests never touch the
    /// user's Keychain or login (`live` gives the real ones).
    fn on_platforms(
        platforms: HashMap<Platform, PlatformAdapters>,
        xcode: impl XcodeProjectReader + 'static,
    ) -> Self {
        Self {
            platforms,
            xcode: Arc::new(xcode),
            api_keys: Arc::new(MemoryKeyStore::default()),
            agent_secrets: Arc::new(MemoryKeyStore::default()),
            login_shell: Arc::new(NoLoginShell),
            agents: None,
            timing: SessionTiming::default(),
            healing: Arc::new(LiveHealing),
        }
        .without_agents()
    }

    /// With these stores for the API key, the agent variables' secrets and the login shell's
    /// variables.
    #[must_use]
    pub fn with_agent_stores(
        self,
        api_keys: impl ApiKeyStore + 'static,
        agent_secrets: impl AgentSecretStore + 'static,
        login_shell: impl LoginShellReading + 'static,
    ) -> Self {
        Self {
            api_keys: Arc::new(api_keys),
            agent_secrets: Arc::new(agent_secrets),
            login_shell: Arc::new(login_shell),
            ..self
        }
    }

    /// With agents running on `backend` instead of `claude`.
    #[must_use]
    pub fn with_agents(self, backend: impl AgentBackend + 'static) -> Self {
        Self {
            agents: Some(Arc::new(backend)),
            ..self
        }
    }

    /// With agents that fail instead of starting a process.
    #[must_use]
    pub fn without_agents(self) -> Self {
        self.with_agents(NoAgents)
    }

    /// With agents running on the `claude` this machine has, signed in as its user.
    #[must_use]
    pub fn with_claude(self) -> Self {
        Self {
            agents: None,
            ..self
        }
    }

    /// With device sessions that wait this long.
    #[must_use]
    pub fn with_timing(self, timing: SessionTiming) -> Self {
        Self { timing, ..self }
    }

    /// With heal sessions reaching their agents through `healing`.
    #[must_use]
    pub fn with_healing(self, healing: impl HealingAdapters + 'static) -> Self {
        Self {
            healing: Arc::new(healing),
            ..self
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
#[track_caller]
pub fn ios_needs_a_mac() -> CrampetError {
    CrampetError::new(Code::Unsupported, "iOS apps need a Mac").with_hint(
        "Crampet builds and runs iOS apps with Xcode and its simulators, which only run on macOS",
    )
}

/// A turn here is a test that forgot its fake.
#[derive(Debug)]
struct NoAgents;

#[async_trait]
impl AgentBackend for NoAgents {
    async fn run(&self, _: Turn) -> Result<ClaudeCodeResult, CrampetError> {
        Err(CrampetError::new(
            Code::AgentBackendUnavailable,
            "This test started an agent without a fake",
        )
        .with_hint("Give its adapters one with `with_agents`"))
    }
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
