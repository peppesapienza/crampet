//! `FlowEditor.swift`.

use std::sync::Arc;
use std::time::Duration;

use crampet_flows::Flow;
use crampet_primitives::{CrampetError, FlowId};
use crampet_projects::Project;

use super::FlowCatalog;

/// One flow's file text under edit: checks it as it changes and saves it in canonical form. The
/// text is the flow file's, so what the YAML view edits is what the structured view shows.
///
/// A check is split in two, [`begin_check`](Self::begin_check) and
/// [`finish_check`](Self::finish_check), so a view can keep typing while one runs: an answer to
/// text that has changed since is dropped. [`check`](Self::check) does both.
#[derive(Debug)]
pub struct FlowEditor {
    pub text: String,
    /// What the file holds, in canonical form.
    saved_text: String,
    /// Why `text` can't be saved, once checked.
    problem: Option<CrampetError>,
    is_saving: bool,
    flow_id: FlowId,
    project: Project,
    catalog: Arc<dyn FlowCatalog>,
}

/// A check of the text as it was, to run away from the editor.
#[derive(Debug)]
pub struct FlowCheck {
    text: String,
    flow_id: FlowId,
    project: Project,
    catalog: Arc<dyn FlowCatalog>,
}

/// What a [`FlowCheck`] found, for the text it checked.
#[derive(Debug)]
pub struct FlowChecked {
    text: String,
    checked: Result<(), CrampetError>,
}

impl FlowCheck {
    pub async fn run(self) -> FlowChecked {
        let checked = self
            .catalog
            .check_flow(&self.text, Some(&self.flow_id), &self.project)
            .await
            .map(|_| ());
        FlowChecked {
            text: self.text,
            checked,
        }
    }
}

impl FlowEditor {
    /// How long typing pauses before `check_after_editing` asks.
    pub const TYPING_PAUSE: Duration = Duration::from_millis(350);

    pub fn new(flow: &Flow, project: Project, catalog: Arc<dyn FlowCatalog>) -> Self {
        let yaml = flow.yaml();
        Self {
            text: yaml.clone(),
            saved_text: yaml,
            problem: None,
            is_saving: false,
            flow_id: flow.id.clone(),
            project,
            catalog,
        }
    }

    pub fn flow_id(&self) -> &FlowId {
        &self.flow_id
    }

    pub fn saved_text(&self) -> &str {
        &self.saved_text
    }

    pub fn problem(&self) -> Option<&CrampetError> {
        self.problem.as_ref()
    }

    pub fn is_saving(&self) -> bool {
        self.is_saving
    }

    pub fn is_dirty(&self) -> bool {
        self.text != self.saved_text
    }

    pub fn can_save(&self) -> bool {
        self.is_dirty() && self.problem.is_none() && !self.is_saving
    }

    /// Waits for typing to pause, then checks. A view restarts it as the text changes, dropping
    /// the wait.
    pub async fn check_after_editing(&mut self) {
        tokio::time::sleep(Self::TYPING_PAUSE).await;
        self.check().await;
    }

    /// Reads the text and checks it against the project's other flows, keeping what it finds in
    /// `problem`.
    pub async fn check(&mut self) {
        if let Some(check) = self.begin_check() {
            let checked = check.run().await;
            self.finish_check(checked);
        }
    }

    /// The check of the text as it is now; `None`, and no problem, when it's what the file holds.
    pub fn begin_check(&mut self) -> Option<FlowCheck> {
        if self.text == self.saved_text {
            self.problem = None;
            return None;
        }
        Some(FlowCheck {
            text: self.text.clone(),
            flow_id: self.flow_id.clone(),
            project: self.project.clone(),
            catalog: Arc::clone(&self.catalog),
        })
    }

    /// Keeps what `checked` found, unless the text has changed since.
    pub fn finish_check(&mut self, checked: FlowChecked) {
        if checked.text == self.text {
            self.problem = checked.checked.err();
        }
    }

    /// Saves the text; the file then holds its canonical form, which the text becomes. Returns
    /// the flow saved, for the table to show.
    pub async fn save(&mut self) -> Option<Flow> {
        let save = self.begin_save()?;
        let saved = save.await;
        self.finish_save(saved)
    }

    /// `save`'s write, to wait on away from the editor; `None` when there's nothing to save.
    pub fn begin_save(
        &mut self,
    ) -> Option<impl Future<Output = Result<Flow, CrampetError>> + Send + 'static> {
        if !self.can_save() {
            return None;
        }
        self.is_saving = true;
        let (text, id, project) = (
            self.text.clone(),
            self.flow_id.clone(),
            self.project.clone(),
        );
        let catalog = Arc::clone(&self.catalog);
        Some(async move { catalog.save_flow(&text, Some(&id), &project).await })
    }

    pub fn finish_save(&mut self, saved: Result<Flow, CrampetError>) -> Option<Flow> {
        self.is_saving = false;
        match saved {
            Ok(flow) => {
                let yaml = flow.yaml();
                self.saved_text.clone_from(&yaml);
                self.text = yaml;
                self.problem = None;
                Some(flow)
            }
            Err(error) => {
                self.problem = Some(error);
                None
            }
        }
    }

    pub fn revert(&mut self) {
        self.text = self.saved_text.clone();
        self.problem = None;
    }

    /// Follows the flow as the files hold it now (another editor saved it): a draft in progress
    /// stays, and becomes a change on top of the new text.
    pub(crate) fn rebase(&mut self, flow: &Flow) {
        let reloaded = flow.yaml();
        if reloaded == self.saved_text {
            return;
        }
        if !self.is_dirty() {
            self.text.clone_from(&reloaded);
        }
        self.saved_text = reloaded;
    }
}
