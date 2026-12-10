//! `Workspace/Runs`: starting runs and following one as the Runs screen shows it.

mod model;
mod setup;
mod view_state;

use async_trait::async_trait;
use crampet_device::DeviceInfo;
use crampet_engine::RunRequest;
use crampet_primitives::{CrampetError, SessionId};
use crampet_projects::Project;

pub use model::RunModel;
pub use setup::RunSetupModel;
pub use view_state::RunViewState;

/// What the app needs to start and stop runs: `Engine::start_run` (its handle's `session`),
/// `Engine::cancel` and `Engine::simulators`.
#[async_trait]
pub trait RunLauncher: Send + Sync + std::fmt::Debug {
    /// Starts a run and returns its session once queued: its progress is the session's events.
    async fn launch(
        &self,
        project: &Project,
        request: RunRequest,
    ) -> Result<SessionId, CrampetError>;

    /// Returns once the session has ended `cancelled`.
    async fn cancel(&self, session: &SessionId);

    /// The simulators a run can pick.
    async fn simulators(&self) -> Result<Vec<DeviceInfo>, CrampetError>;
}
