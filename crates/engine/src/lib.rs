//! Engine (application layer): use cases, sessions as state machines, event logs and the
//! composition of contexts with adapters. The app and the CLI call only this (boundary 1); it may
//! depend on every other crate. See docs/08-interfaces.md §3.
//!
//! Use cases are grouped by topic in their own modules.

mod adapters;
mod agent_stores;
mod agents;
mod authoring;
mod authoring_control;
mod authoring_pipeline;
mod authoring_request;
mod background;
mod builds;
mod claude_setup;
mod configuration;
mod contexts;
mod device_preparation;
mod device_workbench;
mod devices;
pub mod doctor;
mod environments;
pub mod evals;
mod evidence;
mod flows;
mod frames;
mod heal;
mod heal_pipeline;
mod junit;
mod kept_drivers;
mod live;
mod live_session;
mod machine_settings;
mod outcome;
mod pipeline;
pub mod progress;
mod project_watch;
mod projects;
mod recording;
mod request;
mod runs;
pub mod session_event;
mod sessions;
pub mod sign_in;
mod started;
mod trace_log;

use std::collections::HashMap;
use std::fmt;
use std::sync::{Arc, Mutex, PoisonError};
use std::time::SystemTime;

use crampet_persistence::IndexStore;
use crampet_primitives::SessionId;
use crampet_projects::{Project, ProjectRepository};

pub use adapters::{Adapters, PlatformAdapters, ios_needs_a_mac};
pub use authoring_request::{AuthoringHandle, AuthoringReply, AuthoringRequest};
pub use background::{BackgroundStatus, KeptDriver};
pub use configuration::EngineConfiguration;
pub use crampet_agents::KeyStoreName;
pub use crampet_healing::Cause;
pub use crampet_healing::{HealProposal, ProposalStatus};
pub use device_workbench::{DeviceRequest, DeviceToolResult, DeviceWorkbench, WorkbenchTool};
pub use environments::{ValueSummary, value_summary};
pub use evidence::{EvidenceFile, LastGreenEvidence, SessionEvidence, SessionFrame};
pub use heal::proposals::{HealDetail, HealSummary};
pub use heal::{HealHandle, HealRequest};
pub use heal_pipeline::ports::{HealAgents, HealBench, HealLog, HealingAdapters};
pub use junit::{JunitReport, local_hostname};
pub use live_session::EventStream;
pub use outcome::RunOutcome;
pub use project_watch::ProjectWatch;
pub use request::{KeepsDriver, Recording, RunHandle, RunRequest, SessionFiles};
pub use sessions::{SessionKind, SessionSummary, SummaryFlow};
pub use started::StartedSession;

use background::Background;
use kept_drivers::KeptDrivers;
use started::StartedSessions;

/// The application layer's façade: the app and the CLI call only this (boundary 1).
///
/// A handle: clones share the index, opened on first use (D44), and the sessions it started. A
/// project's use cases take the `Project` opening it returned: a checkout, named by its folder,
/// as the same `ProjectId` is every clone's and worktree's (D45).
#[derive(Clone)]
pub struct Engine {
    inner: Arc<Inner>,
}

struct Inner {
    configuration: EngineConfiguration,
    adapters: Adapters,
    index: Mutex<Option<IndexStore>>,
    started: Mutex<StartedSessions>,
    kept_drivers: KeptDrivers,
    background: Option<Background>,
    /// Held by the heal session at work: heals run one after another (ADR-0021).
    healing: Arc<tokio::sync::Mutex<()>>,
    /// The authoring sessions this engine is running, for `reply`.
    authoring: Mutex<HashMap<SessionId, Arc<authoring_control::AuthoringControl>>>,
}

impl Engine {
    /// An engine on this host's real adapters.
    pub fn new(configuration: EngineConfiguration) -> Self {
        let adapters = Adapters::live(&configuration);
        Self::with_adapters(configuration, adapters)
    }

    /// An engine on `adapters`; tests pass fakes. Composing the real ones stays `new`'s job (D44).
    pub fn with_adapters(configuration: EngineConfiguration, adapters: Adapters) -> Self {
        Self {
            inner: Arc::new(Inner {
                background: Background::new(&configuration),
                configuration,
                adapters,
                index: Mutex::new(None),
                started: Mutex::new(StartedSessions::default()),
                kept_drivers: KeptDrivers::default(),
                healing: Arc::default(),
                authoring: Mutex::default(),
            }),
        }
    }

    pub fn configuration(&self) -> &EngineConfiguration {
        &self.inner.configuration
    }

    pub(crate) fn adapters(&self) -> &Adapters {
        &self.inner.adapters
    }

    pub(crate) fn environment(&self) -> &std::collections::BTreeMap<String, String> {
        &self.inner.configuration.environment
    }

    /// The index, opened (and migrated) on first use. `STORAGE_FAILED` when it can't be opened.
    pub fn index(&self) -> Result<IndexStore, crampet_primitives::CrampetError> {
        let mut opened = self
            .inner
            .index
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        if let Some(index) = opened.as_ref() {
            return Ok(index.clone());
        }
        let index = IndexStore::open(&self.inner.configuration.index())?;
        *opened = Some(index.clone());
        Ok(index)
    }

    pub(crate) fn started(&self) -> std::sync::MutexGuard<'_, StartedSessions> {
        self.inner
            .started
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
    }

    pub(crate) fn kept_drivers(&self) -> &KeptDrivers {
        &self.inner.kept_drivers
    }

    pub(crate) fn healing_turn(&self) -> Arc<tokio::sync::Mutex<()>> {
        Arc::clone(&self.inner.healing)
    }

    pub(crate) fn background(&self) -> Option<&Background> {
        self.inner.background.as_ref()
    }

    /// The background service, for a session that `keeps` its driver there.
    pub(crate) fn background_for(&self, keeps: KeepsDriver) -> Option<&Background> {
        // Settings that can't be read are an agent's or `doctor`'s to report, not a run's.
        let is_on =
            keeps == KeepsDriver::InBackground && self.keeps_simulator_ready().unwrap_or(false);
        self.background().filter(|_| is_on)
    }

    pub(crate) fn authoring(
        &self,
    ) -> std::sync::MutexGuard<'_, HashMap<SessionId, Arc<authoring_control::AuthoringControl>>>
    {
        self.inner
            .authoring
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
    }

    /// Records in the index that `project` was opened where it is now. Best effort: the index can
    /// be rebuilt (D37), and a store that can't be written (a read-only home on a CI runner, a
    /// write that waits out the busy timeout) mustn't stop a project from opening; a use case
    /// that needs the row, such as a run, records it and fails there.
    pub(crate) async fn opened(&self, project: &Project) {
        let Ok(index) = self.index() else { return };
        let _ = crampet_persistence::SqliteProjectRepository::new(index)
            .record(project.id(), &project.root, SystemTime::now())
            .await;
    }
}

/// Milliseconds since `since`, for the logs' `elapsed_ms` fields.
pub(crate) fn elapsed_ms(since: std::time::Instant) -> u64 {
    u64::try_from(since.elapsed().as_millis()).unwrap_or(u64::MAX)
}

impl fmt::Debug for Engine {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "Engine({})", self.inner.configuration)
    }
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeMap;

    use super::{Engine, EngineConfiguration};

    /// `DoctorTests.engineDescriptionsLeaveTheEnvironmentOut`.
    #[test]
    fn engine_descriptions_leave_the_environment_out() {
        let engine = Engine::new(EngineConfiguration::new(
            std::env::temp_dir().join("crampet-store"),
            BTreeMap::from([("ANTHROPIC_API_KEY".to_owned(), "sk-secret".to_owned())]),
        ));
        assert!(!format!("{engine:?}").contains("sk-secret"));
        assert!(!format!("{engine:#?}").contains("sk-secret"));
        assert!(!format!("{:?}", engine.configuration()).contains("sk-secret"));
    }
}
