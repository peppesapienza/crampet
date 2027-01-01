//! `Workspace/Heals`: the Heal Inbox, a project's heals, one heal's page and the decision about
//! its proposal, and what a run leads to (docs/09-macos-app.md, Screens).

mod model;
mod proposal;
mod view_state;

use async_trait::async_trait;
use crampet_engine::{HealDetail, HealRequest, HealSummary};
use crampet_primitives::{CrampetError, RunId, SessionId};
use crampet_projects::Project;

pub use model::{HealGroup, HealPage, HealsModel};
pub use proposal::{Picture, Pictures, RepairView};
pub use view_state::{FlowRun, HealCause, HealViewState, TriageView};

/// What the app needs from Engine's heals.
#[async_trait]
pub trait Healing: Send + Sync + std::fmt::Debug {
    /// `Engine::heals`.
    async fn heals(&self, project: &Project) -> Result<Vec<HealSummary>, CrampetError>;

    /// `Engine::heal`.
    async fn heal(&self, project: &Project, id: &SessionId) -> Result<HealDetail, CrampetError>;

    async fn accept_heal(&self, project: &Project, id: &SessionId) -> Result<(), CrampetError>;

    async fn reject_heal(&self, project: &Project, id: &SessionId) -> Result<(), CrampetError>;

    /// `Engine::promote_fallbacks`. A failure is only logged: the run's own results stand.
    async fn promote_fallbacks(&self, project: &Project, run: &RunId);

    /// `Engine::automatic_heal_requests`.
    async fn heal_requests(
        &self,
        project: &Project,
        run: &RunId,
    ) -> Result<Vec<HealRequest>, CrampetError>;

    async fn start_heal(
        &self,
        project: &Project,
        request: HealRequest,
    ) -> Result<SessionId, CrampetError>;
}
