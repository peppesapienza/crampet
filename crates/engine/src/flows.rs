//! `Engine+Flows.swift`: browsing and editing a project's flows, as the app's Flows screen does
//! (#42).

use std::collections::HashMap;
use std::path::PathBuf;

use crampet_execution::{RecordedResult, RunRepository};
use crampet_flows::{Flow, FlowRepository};
use crampet_persistence::{ProjectFolder, SqliteRunRepository};
use crampet_primitives::error::Code;
use crampet_primitives::{CrampetError, FlowId};
use crampet_projects::Project;

use crate::Engine;

impl Engine {
    /// The folder the project's flow files are in, `.crampet/flows`, for the app to reveal. It
    /// may not exist yet: saving the first flow creates it.
    #[must_use]
    pub fn flows_folder(project: &Project) -> PathBuf {
        ProjectFolder::new(&project.root).flows().directory
    }

    /// Reads a flow file's text, as an editor holds it, and checks that it would hold with the
    /// project's other flows, without writing it. `id` is the flow being edited: its id is its
    /// identity, so the text can't change it, which would save another flow beside it.
    /// `FLOW_INVALID` locating the first problem by line and column; also when the text has
    /// another id than `id`, calls a flow no one has, or would share a file with another flow.
    pub async fn check_flow(
        &self,
        yaml: &str,
        id: Option<&FlowId>,
        project: &Project,
    ) -> Result<Flow, CrampetError> {
        let flow = edited(yaml, id)?;
        self.library(project).await?.saving(flow.clone())?;
        Ok(flow)
    }

    /// Checks a flow's text as `check_flow` does and writes it in canonical form, to the file of
    /// the flow with its id or, for a new flow, to the path its id implies. The canonical form
    /// keeps no comments (O4). Fails as `check_flow` does, or with `INTERNAL` naming a file that
    /// couldn't be written.
    pub async fn save_flow(
        &self,
        yaml: &str,
        id: Option<&FlowId>,
        project: &Project,
    ) -> Result<Flow, CrampetError> {
        let flow = edited(yaml, id)?;
        let folder = ProjectFolder::new(&project.root);
        folder.check_exists()?;
        // Checks that it holds with the other flows, as `check_flow` does.
        folder.flows().save(&flow).await?;
        Ok(flow)
    }

    /// Each flow's latest recorded result in the project's run history, by flow id; flows that
    /// never ran have none. `STORAGE_FAILED` when the index can't be read.
    pub async fn last_results(
        &self,
        project: &Project,
    ) -> Result<HashMap<FlowId, RecordedResult>, CrampetError> {
        SqliteRunRepository::new(self.index()?)
            .latest_results(project.id())
            .await
    }
}

/// A flow read from the text under edit. `FLOW_INVALID` when it doesn't read or its id isn't
/// `id`: a flow's id is its identity, so editing it would save another flow beside this one.
fn edited(yaml: &str, id: Option<&FlowId>) -> Result<Flow, CrampetError> {
    let flow = Flow::parse(yaml, None)?;
    match id {
        Some(id) if flow.id != *id => Err(CrampetError::new(
            Code::FlowInvalid,
            format!("The id is `{}`, and this flow's is `{id}`", flow.id),
        )
        .with_hint("A flow's id is its identity: keep it, or save a new flow")),
        _ => Ok(flow),
    }
}
