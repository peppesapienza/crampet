use std::collections::{HashMap, HashSet};
use std::io::{Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};
use std::sync::Arc;

use crampet_engine::LastGreenEvidence;
use crampet_execution::{Likeness, RunResultStatus, StepPath};
use crampet_primitives::error::Code;
use crampet_primitives::{CrampetError, FlowId, SessionId};

use super::snapshot_preview::{Titled, nearest};
use super::{
    EvidenceGroup, EvidenceItem, EvidenceItemKind, EvidenceReading, PreviewElement, SnapshotPreview,
};
use crate::flows::StepRow;
use crate::runs::RunViewState;
use crate::step::Step;

#[derive(Debug, Clone, PartialEq)]
pub enum EvidencePhase {
    Loading,
    Loaded,
    Failed(CrampetError),
}

/// The chosen file, read for the inspector.
#[derive(Debug, Clone, PartialEq)]
pub enum Preview {
    Snapshot(SnapshotPreview),
    /// A PNG's bytes.
    Screenshot(Vec<u8>),
    /// The file's last lines, for a log.
    Log(Vec<String>),
    /// Nothing to draw: the platform's file preview shows it.
    File,
    Failed(String),
}

/// Where a flow that didn't pass stopped.
#[derive(Debug, Clone, PartialEq)]
pub struct Stop {
    pub flow_id: FlowId,
    pub step: Option<StepPath>,
    pub error: Option<CrampetError>,
    /// The step as its flow file writes it.
    pub definition: Option<StepRow>,
    pub screenshot: Option<EvidenceItem>,
    pub snapshot: Option<EvidenceItem>,
    /// `snapshot`, read, with the nearest elements marked: the inspector and Compare reuse it.
    pub(crate) preview: Option<SnapshotPreview>,
    /// What the screen held nearest to what the step looked for, closest first.
    pub nearest: Vec<Candidate>,
    /// The same step in the last run that passed the flow, when it has one.
    pub last_green: Option<LastGreenEvidence>,
}

impl Stop {
    /// Whether `compare` has both screens to show.
    pub fn can_compare(&self) -> bool {
        self.last_green.is_some() && self.step.is_some() && self.preview.is_some()
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct Candidate {
    /// `button "Delete card"`.
    pub title: String,
    pub likenesses: Vec<Likeness>,
}

/// A failing step's screen beside the same step's in the last green run.
#[derive(Debug, Clone, PartialEq)]
pub struct Comparison {
    pub flow_id: FlowId,
    pub step: StepPath,
    pub green: SnapshotPreview,
    pub failing: SnapshotPreview,
    pub last_green: LastGreenEvidence,
}

impl Comparison {
    /// `(removed, added)`.
    pub fn changes(&self) -> (Vec<PreviewElement>, Vec<PreviewElement>) {
        self.failing.changes(&self.green)
    }

    pub fn id(&self) -> String {
        format!("{}/{}", self.flow_id, self.step)
    }
}

/// A session's evidence as its Evidence tab shows it: the files grouped by flow, where each flow
/// that didn't pass stopped, and a preview of the chosen file (D26, D30). The run's view state
/// names the flows and steps, so each call that needs them takes it.
#[derive(Debug)]
pub struct EvidenceModel {
    pub session: SessionId,
    phase: EvidencePhase,
    items: Vec<EvidenceItem>,
    stops: Vec<Stop>,
    /// Only files of this kind; all when `None`.
    pub kind: Option<EvidenceItemKind>,
    /// Narrows the files to those whose flow, step, intent or name contain it.
    pub query: String,
    pub selection: Option<String>,
    preview: Option<Preview>,
    pub comparison: Option<Comparison>,
    /// Why the last `compare` couldn't show the two screens.
    pub comparison_failure: Option<String>,
    /// The file the platform's preview (Quick Look) shows; `None` when it's closed.
    pub quick_look: Option<PathBuf>,
    /// Groups folded or unfolded by hand; the others fold when their flow passed.
    folding: HashMap<String, bool>,
    reader: Arc<dyn EvidenceReading>,
}

impl EvidenceModel {
    /// How much of a log the inspector shows.
    pub const LOG_LINES: usize = 200;

    pub fn new(session: SessionId, reader: Arc<dyn EvidenceReading>) -> Self {
        Self {
            session,
            phase: EvidencePhase::Loading,
            items: Vec::new(),
            stops: Vec::new(),
            kind: None,
            query: String::new(),
            selection: None,
            preview: None,
            comparison: None,
            comparison_failure: None,
            quick_look: None,
            folding: HashMap::new(),
            reader,
        }
    }

    pub fn phase(&self) -> &EvidencePhase {
        &self.phase
    }

    pub fn items(&self) -> &[EvidenceItem] {
        &self.items
    }

    pub fn stops(&self) -> &[Stop] {
        &self.stops
    }

    pub fn preview(&self) -> Option<&Preview> {
        self.preview.as_ref()
    }

    /// Reads the session's files again, then where its flows stopped. Its flows' files appear as
    /// they finish, so the tab calls this whenever another one has; dropping a load for a newer
    /// one leaves what the older found unapplied.
    pub async fn load(&mut self, run: &RunViewState) {
        self.begin_load(run).run(self).await;
    }

    pub fn begin_load(&mut self, run: &RunViewState) -> Step<Self> {
        let (reader, session, run) = (Arc::clone(&self.reader), self.session, run.clone());
        Step::wait(
            async move { reader.evidence(&session).await },
            move |model: &mut Self, evidence| {
                let files = match evidence {
                    Ok(evidence) => evidence.files,
                    Err(error) => {
                        model.phase = EvidencePhase::Failed(error);
                        return Step::Done;
                    }
                };
                model.items = EvidenceItem::items(&files, &run);
                model.phase = EvidencePhase::Loaded;
                if model.selection.is_none() {
                    model.selection = model.stops_first(&run).map(|i| i.path);
                }
                let read = read_stops(
                    Arc::clone(&model.reader),
                    model.session,
                    model.items.clone(),
                    run,
                );
                Step::then(read, Self::finish_load)
            },
        )
    }

    fn finish_load(&mut self, stops: Vec<Stop>) {
        let stopped: HashSet<FlowId> = self.stops.iter().map(|s| s.flow_id.clone()).collect();
        self.stops = stops;
        // A flow that fails while the tab is open is what a reader looks at next, unless
        // they're already on where one stopped.
        if self.selected().is_none_or(|s| !s.is_divergence)
            && let Some(new) = self.stops.iter().find(|s| !stopped.contains(&s.flow_id))
            && let Some(item) = new.screenshot.as_ref().or(new.snapshot.as_ref())
        {
            let item = item.clone();
            self.reveal(&item);
        }
    }

    pub fn count(&self) -> usize {
        self.items.len()
    }

    pub fn bytes(&self) -> u64 {
        self.items.iter().map(|i| i.bytes).sum()
    }

    pub fn count_of(&self, kind: EvidenceItemKind) -> usize {
        self.items.iter().filter(|i| i.kind == kind).count()
    }

    /// The files the filters let through, grouped: the session's own, then each flow's in run
    /// order.
    pub fn groups(&self, run: &RunViewState) -> Vec<EvidenceGroup> {
        let needle = self.query.trim().to_lowercase();
        let shown: Vec<&EvidenceItem> = self
            .items
            .iter()
            .filter(|item| {
                if self.kind.is_some_and(|kind| item.kind != kind) {
                    return false;
                }
                if needle.is_empty() {
                    return true;
                }
                let words = [
                    Some(item.path.clone()),
                    item.flow_id
                        .as_ref()
                        .and_then(|id| run.name(id))
                        .map(str::to_owned),
                    item.step.as_ref().map(StepPath::raw_value),
                    item.intent.clone(),
                ];
                words
                    .into_iter()
                    .flatten()
                    .any(|word| word.to_lowercase().contains(&needle))
            })
            .collect();
        EvidenceItem::grouped(&shown, run)
    }

    pub fn is_folded(&self, group: &EvidenceGroup) -> bool {
        self.folding
            .get(&group.id)
            .copied()
            .unwrap_or(group.status == Some(RunResultStatus::Passed))
    }

    pub fn toggle(&mut self, group: &EvidenceGroup) {
        let folded = self.is_folded(group);
        self.folding.insert(group.id.clone(), !folded);
    }

    /// Moves the selection to the next shown file (`offset` 1) or the previous one (-1).
    pub fn move_selection(&mut self, offset: isize, run: &RunViewState) {
        let shown: Vec<EvidenceItem> = self
            .groups(run)
            .into_iter()
            .filter(|g| !self.is_folded(g))
            .flat_map(|g| g.items)
            .collect();
        if shown.is_empty() {
            return;
        }
        let index = shown
            .iter()
            .position(|i| Some(&i.path) == self.selection.as_ref())
            .map_or(0, |index| index.cast_signed() + offset);
        let last = shown.len() - 1;
        let index = usize::try_from(index.max(0)).unwrap_or(0).min(last);
        self.selection = Some(shown[index].path.clone());
    }

    /// Chooses a file and unfolds its group, as a click on "Where it stopped" does.
    pub fn reveal(&mut self, item: &EvidenceItem) {
        self.folding.insert(item.folder().to_owned(), false);
        self.selection = Some(item.path.clone());
    }

    pub fn selected(&self) -> Option<&EvidenceItem> {
        let selection = self.selection.as_ref()?;
        self.items.iter().find(|i| &i.path == selection)
    }

    /// Opens the platform's preview on the chosen file, or closes it, as Space does in Finder.
    pub fn toggle_quick_look(&mut self) {
        self.quick_look = if self.quick_look.is_none() {
            self.selected().map(|i| i.file.clone())
        } else {
            None
        };
    }

    /// Reads the chosen file for the inspector.
    pub async fn load_preview(&mut self, run: &RunViewState) {
        self.begin_preview(run).run(self).await;
    }

    pub fn begin_preview(&mut self, run: &RunViewState) -> Step<Self> {
        let Some(item) = self.selected().cloned() else {
            self.preview = None;
            return Step::Done;
        };
        let step = item
            .step
            .as_ref()
            .zip(item.flow_id.as_ref())
            .and_then(|(step, flow)| run.step(step, flow))
            .cloned();
        let stopped = self
            .stops
            .iter()
            .find(|s| s.snapshot.as_ref().is_some_and(|s| s.path == item.path))
            .and_then(|s| s.preview.clone());
        let reader = Arc::clone(&self.reader);
        let path = item.path.clone();
        let read = async move {
            match item.kind {
                EvidenceItemKind::Snapshot => {
                    if let Some(stopped) = stopped {
                        Preview::Snapshot(stopped)
                    } else {
                        match reader.snapshot(&item.file).await {
                            Ok(snapshot) => Preview::Snapshot(if item.is_divergence {
                                SnapshotPreview::with_nearest(
                                    &snapshot,
                                    &nearest(step.as_ref(), &snapshot),
                                )
                            } else {
                                SnapshotPreview::new(&snapshot, step.as_ref())
                            }),
                            Err(error) => Preview::Failed(error.message),
                        }
                    }
                }
                EvidenceItemKind::Screenshot => match contents(&item.file).await {
                    Ok(bytes) => Preview::Screenshot(bytes),
                    Err(error) => Preview::Failed(error.message),
                },
                EvidenceItemKind::Log => match Self::tail(&item.file, Self::LOG_LINES).await {
                    Ok(lines) => Preview::Log(lines),
                    Err(error) => Preview::Failed(error.message),
                },
                EvidenceItemKind::CrashReport | EvidenceItemKind::Other => Preview::File,
            }
        };
        Step::then(read, move |model: &mut Self, read| {
            if model.selection.as_ref() == Some(&path) {
                model.preview = Some(read);
            }
        })
    }

    /// The chosen stop's screen beside the same step's in its last green run.
    pub async fn compare(&mut self, stop: &Stop, run: &RunViewState) {
        self.begin_compare(stop, run).run(self).await;
    }

    pub fn begin_compare(&mut self, stop: &Stop, run: &RunViewState) -> Step<Self> {
        let (Some(last_green), Some(path), Some(failing)) =
            (&stop.last_green, &stop.step, &stop.preview)
        else {
            return Step::Done;
        };
        let (last_green, path, failing) = (last_green.clone(), path.clone(), failing.clone());
        let flow_id = stop.flow_id.clone();
        let green_step = run.step(&path, &flow_id).cloned();
        let reader = Arc::clone(&self.reader);
        let file = last_green.snapshot.file.clone();
        Step::then(
            async move { reader.snapshot(&file).await },
            move |model: &mut Self, snapshot| match snapshot {
                Ok(snapshot) => {
                    let green = SnapshotPreview::new(&snapshot, green_step.as_ref());
                    model.comparison = Some(Comparison {
                        flow_id,
                        step: path,
                        green,
                        failing,
                        last_green,
                    });
                }
                Err(error) => model.comparison_failure = Some(error.message),
            },
        )
    }

    /// The first file where a flow stopped, else the first file.
    fn stops_first(&self, run: &RunViewState) -> Option<EvidenceItem> {
        let all: Vec<&EvidenceItem> = self.items.iter().collect();
        let ordered: Vec<EvidenceItem> = EvidenceItem::grouped(&all, run)
            .into_iter()
            .flat_map(|g| g.items)
            .collect();
        ordered
            .iter()
            .find(|i| i.is_divergence && i.kind == EvidenceItemKind::Screenshot)
            .or_else(|| ordered.iter().find(|i| i.is_divergence))
            .or_else(|| ordered.first())
            .cloned()
    }

    /// The last `lines` lines of `file`, read from its end: a run's log is hundreds of KB.
    pub async fn tail(file: &Path, lines: usize) -> Result<Vec<String>, CrampetError> {
        let file = file.to_path_buf();
        blocking(move || tail(&file, lines)).await
    }
}

/// Where each flow that didn't pass stopped, with what the session's files and the index say
/// about it.
async fn read_stops(
    reader: Arc<dyn EvidenceReading>,
    session: SessionId,
    items: Vec<EvidenceItem>,
    run: RunViewState,
) -> Vec<Stop> {
    let run = &run;
    let mut found = Vec::new();
    for latest_attempt in &run.flows {
        let flow = latest_attempt.decisive();
        let Some(result) = &flow.result else { continue };
        if result.status.has_passed() {
            continue;
        }
        let divergences: Vec<&EvidenceItem> = items
            .iter()
            .filter(|i| i.flow_id.as_ref() == Some(&flow.id) && i.is_divergence)
            .collect();
        // The last folder, unless a retry after the verdict's attempt left its own.
        let attempt = if flow.attempt < latest_attempt.attempt {
            Some(flow.attempt)
        } else {
            divergences.iter().map(|i| i.attempt).max()
        };
        let own: Vec<&&EvidenceItem> = divergences
            .iter()
            .filter(|i| Some(i.attempt) == attempt)
            .collect();
        let stopped_step = result
            .stopped_at
            .as_ref()
            .and_then(|path| run.step(path, &flow.id));
        let mut stop = Stop {
            flow_id: flow.id.clone(),
            step: result.stopped_at.clone(),
            error: result.error.clone(),
            definition: stopped_step.map(StepRow::new),
            screenshot: own
                .iter()
                .find(|i| i.kind == EvidenceItemKind::Screenshot)
                .map(|i| (**i).clone()),
            snapshot: own
                .iter()
                .find(|i| i.kind == EvidenceItemKind::Snapshot)
                .map(|i| (**i).clone()),
            preview: None,
            nearest: Vec::new(),
            last_green: None,
        };
        if let Some(file) = &stop.snapshot
            && let Ok(snapshot) = reader.snapshot(&file.file).await
        {
            let nearest = nearest(stopped_step, &snapshot);
            stop.preview = Some(SnapshotPreview::with_nearest(&snapshot, &nearest));
            stop.nearest = nearest
                .iter()
                .map(|c| Candidate {
                    title: c.node.title(),
                    likenesses: c.likenesses.clone(),
                })
                .collect();
        }
        if let Some(path) = &result.stopped_at {
            // A session the index doesn't know (a copied folder) has no history to compare
            // with.
            stop.last_green = reader
                .last_green_evidence(&flow.id, path, &session)
                .await
                .ok()
                .flatten();
        }
        found.push(stop);
    }
    found
}

async fn contents(file: &Path) -> Result<Vec<u8>, CrampetError> {
    let file = file.to_path_buf();
    blocking(move || std::fs::read(&file).map_err(|e| unreadable(&file, e))).await
}

/// Runs file reading off the async workers, as Swift's `@concurrent`.
async fn blocking<T: Send + 'static>(
    read: impl FnOnce() -> Result<T, CrampetError> + Send + 'static,
) -> Result<T, CrampetError> {
    tokio::task::spawn_blocking(read)
        .await
        .map_err(|e| CrampetError::new(Code::StorageFailed, e.to_string()))?
}

#[track_caller]
fn unreadable(file: &Path, error: std::io::Error) -> CrampetError {
    CrampetError::new(
        Code::StorageFailed,
        format!("Couldn't read {}: {error}", file.display()),
    )
    .with_source(error)
}

fn tail(file: &Path, lines: usize) -> Result<Vec<String>, CrampetError> {
    let fail = |e: std::io::Error| unreadable(file, e);
    let mut handle = std::fs::File::open(file).map_err(fail)?;
    let size = handle.seek(SeekFrom::End(0)).map_err(fail)?;
    // A driver log line is well under 512 bytes.
    let window = (lines * 512) as u64;
    handle
        .seek(SeekFrom::Start(size.saturating_sub(window)))
        .map_err(fail)?;
    let mut bytes = Vec::new();
    handle.read_to_end(&mut bytes).map_err(fail)?;
    let text = String::from_utf8_lossy(&bytes);
    let mut all: Vec<&str> = text.split('\n').collect();
    if size > window && !all.is_empty() {
        all.remove(0);
    }
    if all.last() == Some(&"") {
        all.pop();
    }
    let skip = all.len().saturating_sub(lines);
    Ok(all[skip..].iter().map(|l| (*l).to_owned()).collect())
}
