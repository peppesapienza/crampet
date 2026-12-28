//! What a heal session reaches outside Engine through: its agents, which work on the session's
//! device, and the record of heals. `Adapters::with_healing` sets them.

use std::collections::BTreeMap;
use std::fmt;
use std::sync::{Arc, Mutex, PoisonError};

use async_trait::async_trait;
use crampet_agent_tools::{AppRelauncher, ToolBudget};
use crampet_device::DeviceSession;
use crampet_healing::{HealRepository, Healer, Triager};
use crampet_primitives::CrampetError;
use crampet_projects::{Project, SecretProvider};

use crate::live_session::LiveSession;
use crate::session_event::SessionEvent;

/// Dropping the future of any call, here or on the agents, stops what it started.
#[async_trait]
pub trait HealingAdapters: Send + Sync {
    /// Where heals are recorded.
    fn repository(&self) -> Result<Arc<dyn HealRepository>, CrampetError>;

    /// One session's agents; asked once, when its first failure goes to triage.
    async fn agents(&self, bench: HealBench) -> Result<Box<dyn HealAgents>, CrampetError>;
}

#[async_trait]
pub trait HealAgents: Send + Sync {
    fn triager(&self) -> &dyn Triager;

    /// One conversation per failing step, on the bench's device.
    fn healer(&self) -> &dyn Healer;

    /// Stops the agents' tools, however the session ends.
    async fn stop(&self);
}

/// What the agents of one heal session work with.
pub struct HealBench {
    pub project: Project,
    /// The device, where the last run of the flow left it.
    pub device: Arc<DeviceSession>,
    pub relauncher: Arc<dyn AppRelauncher>,
    pub secrets: Arc<dyn SecretProvider>,
    /// The values of the environment's `${vars.*}`, which the Healer types as given. Never
    /// secrets.
    pub variables: BTreeMap<String, String>,
    /// The names of the environment's secrets.
    pub secret_names: Vec<String>,
    /// The healer's budget for the whole session, counted from its start.
    pub budget: Arc<ToolBudget>,
    pub log: Arc<HealLog>,
}

impl fmt::Debug for HealBench {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("HealBench")
            .field("project", &self.project.id())
            .field("secret_names", &self.secret_names)
            .finish_non_exhaustive()
    }
}

/// What the agents say and spend, for the session's log and its cost.
pub struct HealLog {
    session: Arc<LiveSession>,
    budget: Arc<ToolBudget>,
    cost_usd: Mutex<f64>,
}

impl fmt::Debug for HealLog {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("HealLog")
            .field("session", &self.session.id)
            .field("cost_usd", &self.cost_usd())
            .finish_non_exhaustive()
    }
}

impl HealLog {
    pub(crate) fn new(session: Arc<LiveSession>, budget: Arc<ToolBudget>) -> Self {
        Self {
            session,
            budget,
            cost_usd: Mutex::new(0.0),
        }
    }

    // Narration: a log that can't be written fails the session at its next state change.

    /// The agent of `role` started on `model` (D12).
    pub fn started(&self, role: &str, model: &str) {
        let _ = self.session.record(&SessionEvent::AgentStarted {
            role: role.to_owned(),
            model: model.to_owned(),
        });
    }

    pub fn said(&self, role: &str, text: &str) {
        let _ = self.session.record(&SessionEvent::AgentSaid {
            role: role.to_owned(),
            text: text.to_owned(),
        });
    }

    /// What one `claude` invocation spent, which counts against the session's budget.
    pub fn spent(&self, role: &str, turns: i64, cost_usd: f64) {
        self.budget.add(turns, cost_usd);
        *self.cost() += cost_usd;
        let _ = self.session.record(&SessionEvent::AgentSpent {
            role: role.to_owned(),
            turns,
            cost_usd,
        });
    }

    pub(crate) fn budget(&self) -> Arc<ToolBudget> {
        Arc::clone(&self.budget)
    }

    pub(crate) fn cost_usd(&self) -> f64 {
        *self.cost()
    }

    fn cost(&self) -> std::sync::MutexGuard<'_, f64> {
        self.cost_usd.lock().unwrap_or_else(PoisonError::into_inner)
    }
}
