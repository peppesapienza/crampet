use std::collections::HashMap;
use std::path::PathBuf;

use crampet_engine::EvidenceFile;
use crampet_execution::{EvidenceFormat, EvidenceKind, EvidenceName, RunResultStatus, StepPath};
use crampet_primitives::FlowId;

use crate::runs::RunViewState;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum EvidenceItemKind {
    Snapshot,
    Screenshot,
    Log,
    CrashReport,
    Other,
}

/// One file of a session's evidence, with what its D30 name says: the flow and step it shows.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct EvidenceItem {
    /// Under `artifacts/`.
    pub path: String,
    pub bytes: u64,
    pub file: PathBuf,
    pub kind: EvidenceItemKind,
    /// `None` for the session's own files, such as `driver.log`.
    pub flow_id: Option<FlowId>,
    /// 1 for a flow's first run, and for the session's own files; a retry's folder says which.
    pub attempt: u32,
    /// The step it shows: its own, or the step its flow stopped at.
    pub step: Option<StepPath>,
    /// The screen where its flow stopped (`divergence.*`, `crash.ips`).
    pub is_divergence: bool,
    /// Its step's intent, as the run logged it.
    pub intent: Option<String>,
}

impl EvidenceItem {
    /// `run` names the step a flow stopped at, and each step's intent; `latest_attempts` gives
    /// each flow's last run, the one its result's `stopped_at` is of.
    fn new(
        file: &EvidenceFile,
        run: &RunViewState,
        latest_attempts: &HashMap<FlowId, u32>,
    ) -> Self {
        let Some(name) = EvidenceName::new(&file.path) else {
            return Self {
                path: file.path.clone(),
                bytes: file.bytes,
                file: file.file.clone(),
                kind: if std::path::Path::new(&file.path)
                    .extension()
                    .is_some_and(|e| e.eq_ignore_ascii_case("log"))
                {
                    EvidenceItemKind::Log
                } else {
                    EvidenceItemKind::Other
                },
                flow_id: None,
                attempt: 1,
                step: None,
                is_divergence: false,
                intent: None,
            };
        };
        // An earlier attempt's stop isn't the result's: the log only has the last one's.
        let is_latest = Some(&name.attempt) == latest_attempts.get(&name.flow_id).or(Some(&1));
        let step = name.step.clone().or_else(|| {
            is_latest
                .then(|| {
                    run.flows
                        .iter()
                        .find(|f| f.id == name.flow_id)
                        .and_then(|f| f.result.as_ref())
                        .and_then(|r| r.stopped_at.clone())
                })
                .flatten()
        });
        let intent = step
            .as_ref()
            .and_then(|step| run.intent(step, &name.flow_id))
            .map(str::to_owned);
        Self {
            path: file.path.clone(),
            bytes: file.bytes,
            file: file.file.clone(),
            kind: match name.format {
                EvidenceFormat::Snapshot => EvidenceItemKind::Snapshot,
                EvidenceFormat::Screenshot => EvidenceItemKind::Screenshot,
                EvidenceFormat::CrashReport => EvidenceItemKind::CrashReport,
            },
            attempt: name.attempt,
            is_divergence: name.kind != EvidenceKind::Step,
            flow_id: Some(name.flow_id),
            step,
            intent,
        }
    }

    pub fn id(&self) -> &str {
        &self.path
    }

    /// The file's name, without its folder.
    pub fn name(&self) -> &str {
        self.path.rsplit('/').next().unwrap_or_default()
    }

    /// The flow folder it's in: the flow's id, `@<attempt>` for a retry; `""` for the session's
    /// own.
    pub fn folder(&self) -> &str {
        if self.flow_id.is_none() {
            ""
        } else {
            self.path.split('/').next().unwrap_or_default()
        }
    }

    /// The files as the Evidence tab shows them, each named by `run`.
    pub(crate) fn items(files: &[EvidenceFile], run: &RunViewState) -> Vec<EvidenceItem> {
        let mut latest: HashMap<FlowId, u32> = HashMap::new();
        for name in files.iter().filter_map(|f| EvidenceName::new(&f.path)) {
            let attempt = latest.entry(name.flow_id).or_insert(name.attempt);
            *attempt = (*attempt).max(name.attempt);
        }
        files
            .iter()
            .map(|file| EvidenceItem::new(file, run, &latest))
            .collect()
    }

    /// The session's own files first, then each flow's in the run's order, a flow the log
    /// doesn't name (a copied folder) after them by name.
    pub(crate) fn grouped(items: &[&EvidenceItem], run: &RunViewState) -> Vec<EvidenceGroup> {
        let mut order: HashMap<&FlowId, usize> = HashMap::new();
        for (index, flow) in run.flows.iter().enumerate() {
            order.entry(&flow.id).or_insert(index);
        }
        let mut folders: Vec<(&str, Vec<EvidenceItem>)> = Vec::new();
        for item in items {
            match folders.iter_mut().find(|(f, _)| *f == item.folder()) {
                Some((_, grouped)) => grouped.push((*item).clone()),
                None => folders.push((item.folder(), vec![(*item).clone()])),
            }
        }
        let rank = |items: &[EvidenceItem]| {
            items
                .first()
                .and_then(|i| i.flow_id.as_ref())
                .and_then(|id| order.get(id).copied())
                .unwrap_or(usize::MAX)
        };
        folders.sort_by(|(left, left_items), (right, right_items)| {
            right
                .is_empty()
                .cmp(&left.is_empty())
                .then_with(|| rank(left_items).cmp(&rank(right_items)))
                .then_with(|| left.cmp(right))
        });
        folders
            .into_iter()
            .map(|(folder, items)| {
                let flow_id = items.first().and_then(|i| i.flow_id.clone());
                // Each attempt has a folder of its own.
                let attempt = items.first().map_or(1, |item| item.attempt);
                let status = flow_id.as_ref().and_then(|id| {
                    run.flows
                        .iter()
                        .find(|f| &f.id == id)
                        .and_then(|f| f.attempt(attempt))
                        .and_then(|f| f.result.as_ref())
                        .map(|r| r.status)
                });
                EvidenceGroup {
                    id: folder.to_owned(),
                    flow_id,
                    status,
                    items,
                }
            })
            .collect()
    }
}

/// A flow run's files, or the session's own, as the Evidence tab lists them.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct EvidenceGroup {
    /// The flow folder; `""` for the session's own files.
    pub id: String,
    pub flow_id: Option<FlowId>,
    /// `None` for the session's files, and a flow that hasn't finished.
    pub status: Option<RunResultStatus>,
    pub items: Vec<EvidenceItem>,
}

impl EvidenceGroup {
    pub fn bytes(&self) -> u64 {
        self.items.iter().map(|i| i.bytes).sum()
    }
}

impl RunViewState {
    /// The intent of the step at `path` of `flow`'s run, as the log gives it.
    pub fn intent(&self, path: &StepPath, flow: &FlowId) -> Option<&str> {
        self.flows
            .iter()
            .find(|f| &f.id == flow)
            .and_then(|f| f.intent(path))
    }
}
