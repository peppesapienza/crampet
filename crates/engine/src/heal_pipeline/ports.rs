//! What a heal session reaches its agents through, which work on the session's device.
//! `Adapters::with_healing` replaces the live ones.

use std::collections::BTreeMap;
use std::fmt;
use std::path::PathBuf;
use std::sync::{Arc, Mutex, PoisonError};

use async_trait::async_trait;
use crampet_agent_tools::{AppRelauncher, ToolBudget};
use crampet_agents::claude_code::Content;
use crampet_agents::{AgentBackend, AgentRole};
use crampet_device::DeviceSession;
use crampet_healing::{Healer, Triager};
use crampet_primitives::CrampetError;
use crampet_projects::{Project, SecretProvider};

use crate::live_session::LiveSession;

/// Dropping the future of any call, here or on the agents, stops what it started.
#[async_trait]
pub trait HealingAdapters: Send + Sync {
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
    /// What the agents run on.
    pub backend: Arc<dyn AgentBackend>,
    /// Holds the agents' working directories.
    pub scratch: PathBuf,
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

    pub fn started(&self, role: AgentRole, model: &str) {
        self.session.agent_started(role, model);
    }

    pub fn said(&self, role: AgentRole, contents: &[Content]) {
        self.session.agent_said(role, contents);
    }

    /// What one `claude` invocation spent, which counts against the session's budget.
    pub fn spent(&self, role: AgentRole, turns: i64, cost_usd: f64) {
        self.budget.add(turns, cost_usd);
        *self.cost() += cost_usd;
        self.session.agent_spent(role, turns, cost_usd);
    }

    pub(crate) fn session(&self) -> &Arc<LiveSession> {
        &self.session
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
