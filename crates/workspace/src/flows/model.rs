//! `FlowsModel.swift`.

use std::collections::{BTreeSet, HashMap};
use std::path::PathBuf;
use std::sync::Arc;

use crampet_execution::RecordedResult;
use crampet_flows::{Flow, Grade};
use crampet_primitives::{CrampetError, FlowId};
use crampet_projects::Project;

use super::{FlowCatalog, FlowEditor, FlowRow};
use crate::step::Step;

#[derive(Debug, Clone, PartialEq)]
pub enum FlowsPhase {
    Loading,
    Loaded,
    /// The flows don't read as a set; the error names every problem.
    Failed(CrampetError),
}

/// The Flows screen's state: the checkout's flows with their last results, the table's filters
/// and the editor of each flow opened. Views bind to it and send it intents.
#[derive(Debug)]
pub struct FlowsModel {
    phase: FlowsPhase,
    rows: Vec<FlowRow>,
    pub search_text: String,
    pub selected_tag: Option<String>,
    /// The flow the screen shows in full, as the stack's pushed destination.
    pub opened_flow: Option<FlowId>,
    project: Project,
    catalog: Arc<dyn FlowCatalog>,
    /// Kept while the screen lives, so a draft survives going back to the table.
    editors: HashMap<FlowId, FlowEditor>,
}

impl FlowsModel {
    pub fn new(project: Project, catalog: Arc<dyn FlowCatalog>) -> Self {
        Self {
            phase: FlowsPhase::Loading,
            rows: Vec::new(),
            search_text: String::new(),
            selected_tag: None,
            opened_flow: None,
            project,
            catalog,
            editors: HashMap::new(),
        }
    }

    pub fn phase(&self) -> &FlowsPhase {
        &self.phase
    }

    pub fn rows(&self) -> &[FlowRow] {
        &self.rows
    }

    /// Where the flow files are, to reveal in the file manager.
    pub fn folder(&self) -> PathBuf {
        self.catalog.flows_folder(&self.project)
    }

    /// Every tag some flow has, sorted.
    pub fn tags(&self) -> Vec<String> {
        let tags: BTreeSet<&String> = self.rows.iter().flat_map(|r| &r.flow.tags).collect();
        tags.into_iter().cloned().collect()
    }

    /// The rows the search and the tag filter leave, in id order.
    pub fn visible_rows(&self) -> Vec<&FlowRow> {
        self.rows
            .iter()
            .filter(|row| {
                self.selected_tag
                    .as_ref()
                    .is_none_or(|tag| row.flow.tags.contains(tag))
                    && row.matches(&self.search_text)
            })
            .collect()
    }

    /// How many flows have `grade` as their weakest selector's, for the selector-debt summary.
    pub fn flow_count(&self, weakest_grade: Grade) -> usize {
        self.rows
            .iter()
            .filter(|r| r.worst_grade() == Some(weakest_grade))
            .count()
    }

    pub fn row(&self, id: &FlowId) -> Option<&FlowRow> {
        self.rows.iter().find(|r| r.id() == id)
    }

    /// Reads the flows and their last results afresh. The results are a nicety: without the run
    /// index the table shows the flows with none.
    pub async fn load(&mut self) {
        self.begin_load().run(self).await;
    }

    pub fn begin_load(&mut self) -> Step<Self> {
        let (catalog, project) = (Arc::clone(&self.catalog), self.project.clone());
        Step::then(
            async move {
                let flows = catalog.all_flows(&project).await?;
                let results = catalog.last_results(&project).await.unwrap_or_default();
                Ok((flows, results))
            },
            Self::finish_load,
        )
    }

    fn finish_load(
        &mut self,
        loaded: Result<(Vec<Flow>, HashMap<FlowId, RecordedResult>), CrampetError>,
    ) {
        let (flows, mut results) = match loaded {
            Ok(loaded) => loaded,
            Err(error) => {
                self.phase = FlowsPhase::Failed(error);
                return;
            }
        };
        self.rows = flows
            .into_iter()
            .map(|flow| {
                let result = results.remove(&flow.id);
                FlowRow::new(flow, result)
            })
            .collect();
        for row in &self.rows {
            if let Some(editor) = self.editors.get_mut(row.id()) {
                editor.rebase(&row.flow);
            }
        }
        if let Some(opened) = &self.opened_flow
            && self.row(opened).is_none()
        {
            self.opened_flow = None;
        }
        if let Some(tag) = &self.selected_tag
            && !self.tags().contains(tag)
        {
            self.selected_tag = None;
        }
        self.phase = FlowsPhase::Loaded;
    }

    /// Shows a flow just saved, without reading every file and result again.
    fn replace_row(&mut self, flow: Flow) {
        if let Some(row) = self.rows.iter_mut().find(|r| r.id() == &flow.id) {
            *row = FlowRow::new(flow, row.last_result.take());
        }
    }

    /// The editor of the flow `id`, kept for as long as the screen lives.
    pub fn editor(&mut self, id: &FlowId) -> Option<&mut FlowEditor> {
        if !self.editors.contains_key(id) {
            let row = self.rows.iter().find(|r| r.id() == id)?;
            let editor =
                FlowEditor::new(&row.flow, self.project.clone(), Arc::clone(&self.catalog));
            self.editors.insert(id.clone(), editor);
        }
        self.editors.get_mut(id)
    }

    /// Saves the editor of `id` and shows the flow saved in the table: Swift's `onSaved`.
    pub async fn save(&mut self, id: &FlowId) {
        self.begin_save(id).run(self).await;
    }

    pub fn begin_save(&mut self, id: &FlowId) -> Step<Self> {
        let Some(save) = self.editors.get_mut(id).and_then(FlowEditor::begin_save) else {
            return Step::Done;
        };
        let id = id.clone();
        Step::then(save, move |model: &mut Self, saved| {
            let Some(editor) = model.editors.get_mut(&id) else {
                return;
            };
            if let Some(flow) = editor.finish_save(saved) {
                model.replace_row(flow);
            }
        })
    }

    /// The editor of `id` checks its text once typing pauses: a view starts it on each change,
    /// dropping the one before.
    pub fn begin_check_after_editing(&mut self, id: &FlowId) -> Step<Self> {
        let id = id.clone();
        // The timer is made when the job first runs, on the runtime that runs it: a view's thread
        // has none.
        Step::wait(
            async { tokio::time::sleep(FlowEditor::TYPING_PAUSE).await },
            move |model: &mut Self, ()| model.begin_check(&id),
        )
    }

    pub fn begin_check(&mut self, id: &FlowId) -> Step<Self> {
        let Some(check) = self.editors.get_mut(id).and_then(FlowEditor::begin_check) else {
            return Step::Done;
        };
        let id = id.clone();
        Step::then(check.run(), move |model: &mut Self, checked| {
            if let Some(editor) = model.editors.get_mut(&id) {
                editor.finish_check(checked);
            }
        })
    }
}
