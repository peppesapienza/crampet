use std::collections::BTreeMap;
use std::fmt;
use std::path::{Path, PathBuf};

use crampet_primitives::CrampetError;

/// What an `Engine` is built from (D44): where this machine's store is, and the process
/// environment. The app and the CLI use `from_process`; tests pass a temporary store and
/// environment.
///
/// It names no secret provider: since D40 a run's secrets depend on its environment, so Engine
/// builds the provider per run from `environment`.
#[derive(Clone)]
pub struct EngineConfiguration {
    /// The folder of this machine's store (docs/02-architecture.md §5): `crampet.sqlite`, the
    /// sessions' folders and the build caches. Nothing is created until it's written to.
    pub store: PathBuf,
    /// Where a pipeline passes an environment's values: `SECRET_<NAME>` and the declared `vars`
    /// override the environment's file (D39, D40). It may hold secrets, so the configuration
    /// prints without it.
    pub environment: BTreeMap<String, String>,
    /// The `crampet` that `KeepsDriver::InBackground` starts the background service with; `None`
    /// never starts one.
    pub background: Option<PathBuf>,
}

impl EngineConfiguration {
    pub fn new(store: impl Into<PathBuf>, environment: BTreeMap<String, String>) -> Self {
        Self {
            store: store.into(),
            environment,
            background: None,
        }
    }

    #[must_use]
    pub fn with_background(mut self, crampet: Option<PathBuf>) -> Self {
        self.background = crampet;
        self
    }

    /// The store `CRAMPET_STORE` names, else the OS's (`~/Library/Application Support/Crampet` on
    /// macOS), with this process's environment. Fails with `STORAGE_FAILED` without a home folder.
    pub fn from_process() -> Result<Self, CrampetError> {
        let store = crampet_persistence::store::default_location()?;
        Ok(Self::new(
            // The background service runs in another folder.
            std::path::absolute(&store).unwrap_or(store),
            crampet_secrets::process_environment(),
        ))
    }

    pub(crate) fn index(&self) -> PathBuf {
        crampet_persistence::store::index_file(&self.store)
    }

    /// This machine's settings (`MachineSettings`), which agents' sign-in keeps (M6).
    pub fn settings(&self) -> PathBuf {
        self.store.join("settings.json")
    }

    /// The `CrampetDriver` build cache that runs and `doctor` share (D55).
    pub fn driver_cache(&self) -> PathBuf {
        self.store.join("driver")
    }

    /// Where the platforms' builds go, so a test's store keeps its builds too.
    pub fn builds(&self) -> PathBuf {
        self.store.join("builds")
    }

    pub fn store(&self) -> &Path {
        &self.store
    }
}

impl fmt::Debug for EngineConfiguration {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "EngineConfiguration(store: {})", self.store.display())
    }
}

impl fmt::Display for EngineConfiguration {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        fmt::Debug::fmt(self, f)
    }
}
