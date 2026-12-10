//! `Workspace/Flows`: a checkout's flows to browse and edit.

mod editor;
mod model;
mod row;
mod step_row;

use std::collections::HashMap;
use std::path::PathBuf;

use async_trait::async_trait;
use crampet_execution::RecordedResult;
use crampet_flows::Flow;
use crampet_primitives::{CrampetError, FlowId};
use crampet_projects::Project;

pub use editor::{FlowCheck, FlowChecked, FlowEditor};
pub use model::{FlowsModel, FlowsPhase};
pub use row::FlowRow;
pub use step_row::StepRow;

/// A checkout's flows, to browse and edit: `Engine::all_flows`; the rest is #308's
/// (`flows_folder`, `last_results`, `check_flow`, `save_flow`).
#[async_trait]
pub trait FlowCatalog: Send + Sync + std::fmt::Debug {
    /// Fails with `FLOW_INVALID` when the flows don't read as a set.
    async fn all_flows(&self, project: &Project) -> Result<Vec<Flow>, CrampetError>;

    /// Where the flow files are, `.crampet/flows`; it may not exist yet.
    fn flows_folder(&self, project: &Project) -> PathBuf;

    async fn last_results(
        &self,
        project: &Project,
    ) -> Result<HashMap<FlowId, RecordedResult>, CrampetError>;

    /// Reads `yaml` and checks that it holds with the other flows, without saving it. `id` is the
    /// flow being edited, whose id the text can't change. Fails with a `FLOW_INVALID` locating
    /// the problem.
    async fn check_flow(
        &self,
        yaml: &str,
        id: Option<&FlowId>,
        project: &Project,
    ) -> Result<Flow, CrampetError>;

    /// Saves `yaml` in canonical form, as `check_flow` checks it.
    async fn save_flow(
        &self,
        yaml: &str,
        id: Option<&FlowId>,
        project: &Project,
    ) -> Result<Flow, CrampetError>;
}
