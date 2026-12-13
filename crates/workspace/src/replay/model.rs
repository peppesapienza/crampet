use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use crampet_engine::session_event::SessionEntry;
use crampet_engine::{SessionEvidence, SessionFrame};

use crampet_execution::StepPath;
use crampet_primitives::{CrampetError, FlowId, SessionId};

use super::{FrameTrackReading, ReplayEvent, ReplayTimeline};
use crate::evidence::{EvidenceItem, EvidenceItemKind, EvidenceReading, SnapshotPreview, nearest};
use crate::runs::RunViewState;
use crate::sessions::SessionEvents;
use crate::step::Step;

#[derive(Debug, Clone, PartialEq)]
pub enum ReplayPhase {
    /// Nothing read yet: `begin_load` reads the session when the replay first shows.
    Idle,
    Loading,
    Loaded,
    Failed(CrampetError),
}

/// The speeds J and L step through.
pub const SPEEDS: [f64; 6] = [0.25, 0.5, 1., 2., 4., 8.];
const NORMAL_SPEED: usize = 2;
/// The pictures read around the playhead: a little behind it, more ahead, as it plays forward.
const BEHIND: Duration = Duration::from_secs(2);
const AHEAD: Duration = Duration::from_secs(8);
/// Pictures further than this from the playhead are dropped, but for the steps' thumbnails.
const KEPT: Duration = Duration::from_secs(30);

/// A finished session played back (D62, D81): its [`ReplayTimeline`], the playhead, and what the
/// view draws at it (the track's pictures, each step's snapshot). The view drives playback with
/// `advance`.
#[derive(Debug)]
pub struct ReplayModel {
    pub session: SessionId,
    phase: ReplayPhase,
    timeline: ReplayTimeline,
    run: RunViewState,
    position: Duration,
    is_playing: bool,
    speed: usize,
    /// The event ←/→ move from: the one chosen last, or the last one the playhead passed.
    cursor: Option<usize>,
    /// The track's JPEGs by file: the steps' thumbnails and those near the playhead.
    pictures: HashMap<PathBuf, Arc<Vec<u8>>>,
    /// Pictures being read, so a second `begin_pictures` doesn't read them again.
    reading: HashSet<PathBuf>,
    /// Each step's own snapshot (D26), the exact evidence where a picture is only close.
    snapshots: HashMap<(FlowId, StepPath), SnapshotPreview>,
    /// Why the track or a picture couldn't be read; the replay goes on with the snapshots.
    pub frames_failure: Option<String>,
    events: Arc<dyn SessionEvents>,
    frames: Arc<dyn FrameTrackReading>,
    evidence: Arc<dyn EvidenceReading>,
}

impl ReplayModel {
    pub fn new(
        session: SessionId,
        events: Arc<dyn SessionEvents>,
        frames: Arc<dyn FrameTrackReading>,
        evidence: Arc<dyn EvidenceReading>,
    ) -> Self {
        Self {
            session,
            phase: ReplayPhase::Idle,
            timeline: ReplayTimeline::default(),
            run: RunViewState::default(),
            position: Duration::ZERO,
            is_playing: false,
            speed: NORMAL_SPEED,
            cursor: None,
            pictures: HashMap::new(),
            reading: HashSet::new(),
            snapshots: HashMap::new(),
            frames_failure: None,
            events,
            frames,
            evidence,
        }
    }

    pub fn phase(&self) -> &ReplayPhase {
        &self.phase
    }

    pub fn timeline(&self) -> &ReplayTimeline {
        &self.timeline
    }

    /// The session's run, as its log folds: what names its flows and steps.
    pub fn run(&self) -> &RunViewState {
        &self.run
    }

    pub fn position(&self) -> Duration {
        self.position
    }

    pub fn is_playing(&self) -> bool {
        self.is_playing
    }

    pub fn speed(&self) -> f64 {
        SPEEDS[self.speed]
    }

    pub fn cursor(&self) -> Option<usize> {
        self.cursor
    }

    /// The step the inspector shows: the one the playhead is in, or the last before it.
    pub fn current_step(&self) -> Option<&ReplayEvent> {
        self.timeline
            .step_at(self.position)
            .map(|index| &self.timeline.events()[index])
    }

    /// The picture at the playhead, and its JPEG once read.
    pub fn frame(&self) -> Option<(&SessionFrame, Option<&[u8]>)> {
        let frame = self.timeline.frame_at(self.position)?;
        Some((frame, self.picture(frame)))
    }

    pub fn picture(&self, frame: &SessionFrame) -> Option<&[u8]> {
        self.jpeg(&frame.file)
    }

    /// The JPEG of `file` while it's read and kept.
    pub fn jpeg(&self, file: &Path) -> Option<&[u8]> {
        self.pictures.get(file).map(|jpeg| jpeg.as_slice())
    }

    pub fn snapshot(&self, flow: &FlowId, step: &StepPath) -> Option<&SnapshotPreview> {
        self.snapshots.get(&(flow.clone(), step.clone()))
    }

    /// Reads the session's log, its frame track and its evidence, then the pictures near the
    /// playhead, the steps' thumbnails and each step's snapshot. A track or evidence that doesn't
    /// read leaves the replay without them. A model of another session drops what this reads.
    pub async fn load(&mut self) {
        self.begin_load().run(self).await;
    }

    pub fn begin_load(&mut self) -> Step<Self> {
        self.phase = ReplayPhase::Loading;
        let (events, frames, evidence, session) = (
            Arc::clone(&self.events),
            Arc::clone(&self.frames),
            Arc::clone(&self.evidence),
            self.session,
        );
        Step::wait(
            async move {
                let entries = events.events(&session, 1).await.collect().await;
                let track = frames.frame_track(&session).await;
                let files = evidence.evidence(&session).await;
                (entries, track, files)
            },
            move |model: &mut Self, (entries, track, files)| {
                if model.session != session {
                    return Step::Done;
                }
                let entries: Vec<SessionEntry> = match entries {
                    Ok(entries) => entries,
                    Err(error) => {
                        model.phase = ReplayPhase::Failed(error);
                        return Step::Done;
                    }
                };
                let track = track.unwrap_or_else(|error| {
                    model.frames_failure = Some(error.message);
                    Vec::new()
                });
                let mut run = RunViewState::default();
                for entry in &entries {
                    run.apply(entry);
                }
                model.timeline = ReplayTimeline::new(&entries, track);
                model.run = run;
                model.phase = ReplayPhase::Loaded;
                model.seek(Duration::ZERO);
                let snapshots = read_snapshots(
                    Arc::clone(&model.evidence),
                    files.ok(),
                    model.run.clone(),
                    model.timeline.events().to_vec(),
                );
                Step::All(vec![
                    model.begin_pictures(),
                    Step::then(snapshots, move |model: &mut Self, snapshots| {
                        if model.session == session {
                            model.snapshots = snapshots;
                        }
                    }),
                ])
            },
        )
    }

    /// Reads the pictures the view needs that aren't read yet, and drops those far from the
    /// playhead; the view calls it as the playhead moves.
    pub async fn load_pictures(&mut self) {
        self.begin_pictures().run(self).await;
    }

    pub fn begin_pictures(&mut self) -> Step<Self> {
        if self.phase != ReplayPhase::Loaded || !self.timeline.has_frames() {
            return Step::Done;
        }
        let thumbnails: HashSet<PathBuf> = self
            .timeline
            .events()
            .iter()
            .filter_map(|event| self.timeline.thumbnail(event))
            .map(|frame| frame.file.clone())
            .collect();
        let kept: HashSet<PathBuf> = self.around(KEPT, KEPT).into_iter().collect();
        self.pictures
            .retain(|file, _| kept.contains(file) || thumbnails.contains(file));
        // The playhead's picture on its own, so it shows before the rest are read.
        let mut near = self.around(BEHIND, AHEAD);
        let rest = near.split_off(near.len().min(1));
        let session = self.session;
        let mut jobs = Vec::new();
        for files in [near, rest, thumbnails.into_iter().collect()] {
            let missing: Vec<PathBuf> = files
                .into_iter()
                .filter(|file| {
                    !self.pictures.contains_key(file) && self.reading.insert(file.clone())
                })
                .collect();
            if missing.is_empty() {
                continue;
            }
            jobs.push(Step::then(
                read_pictures(missing.clone()),
                move |model: &mut Self, (pictures, failure)| {
                    if model.session != session {
                        return;
                    }
                    for file in &missing {
                        model.reading.remove(file);
                    }
                    model.pictures.extend(pictures);
                    if model.frames_failure.is_none() {
                        model.frames_failure = failure;
                    }
                },
            ));
        }
        if jobs.is_empty() {
            Step::Done
        } else {
            Step::All(jobs)
        }
    }

    /// The distinct pictures from `behind` the playhead to `ahead` of it, the playhead's first.
    fn around(&self, behind: Duration, ahead: Duration) -> Vec<PathBuf> {
        let mut files: Vec<PathBuf> = self
            .timeline
            .frame_at(self.position)
            .map(|frame| frame.file.clone())
            .into_iter()
            .collect();
        let Some(start) = self.timeline.start() else {
            return files;
        };
        let from = start + self.position.saturating_sub(behind);
        let to = start + self.position + ahead;
        for frame in self.timeline.frames() {
            if frame.at >= from && frame.at <= to && !files.contains(&frame.file) {
                files.push(frame.file.clone());
            }
        }
        files
    }

    /// Moves the playhead to `at`, within the timeline.
    pub fn seek(&mut self, at: Duration) {
        self.position = at.min(self.timeline.duration());
        self.cursor = self.timeline.event_at(self.position);
    }

    /// Moves the playhead to event `index`, as a click in the list or on a marker does.
    pub fn select(&mut self, index: usize) {
        let Some(event) = self.timeline.events().get(index) else {
            return;
        };
        self.position = event.at;
        self.cursor = Some(index);
    }

    /// → : the event after the cursor's.
    pub fn next_event(&mut self) {
        let next = self.cursor.map_or(0, |cursor| cursor + 1);
        if next < self.timeline.events().len() {
            self.select(next);
        }
    }

    /// ← : back to the cursor's event when the playhead has gone past it, else the one before.
    pub fn previous_event(&mut self) {
        let Some(cursor) = self.cursor else { return };
        if self.position > self.timeline.events()[cursor].at {
            self.select(cursor);
        } else if let Some(previous) = cursor.checked_sub(1) {
            self.select(previous);
        }
    }

    /// Space: plays from the start again once the playhead is at the end.
    pub fn toggle_playing(&mut self) {
        if !self.is_playing && self.position >= self.timeline.duration() {
            self.seek(Duration::ZERO);
        }
        self.is_playing = !self.is_playing && !self.timeline.is_empty();
    }

    /// K.
    pub fn pause(&mut self) {
        self.is_playing = false;
    }

    /// L: faster, playing.
    pub fn faster(&mut self) {
        self.speed = (self.speed + 1).min(SPEEDS.len() - 1);
        if !self.is_playing {
            self.toggle_playing();
        }
    }

    /// J: slower.
    pub fn slower(&mut self) {
        self.speed = self.speed.saturating_sub(1);
    }

    /// Plays on by `elapsed` of wall time at the speed; stops at the end.
    pub fn advance(&mut self, elapsed: Duration) {
        if !self.is_playing {
            return;
        }
        let end = self.timeline.duration();
        self.position = (self.position + elapsed.mul_f64(self.speed())).min(end);
        if self.position >= end {
            self.is_playing = false;
        }
        let passed = self.timeline.event_at(self.position);
        let events = self.timeline.events();
        // Events at one moment keep the one chosen among them.
        if self
            .cursor
            .is_none_or(|cursor| passed.is_some_and(|passed| events[passed].at > events[cursor].at))
        {
            self.cursor = passed;
        }
    }
}

/// The pictures in `files`, and why one couldn't be read.
async fn read_pictures(files: Vec<PathBuf>) -> (HashMap<PathBuf, Arc<Vec<u8>>>, Option<String>) {
    tokio::task::spawn_blocking(move || {
        let mut pictures = HashMap::new();
        let mut failure = None;
        for file in files {
            match std::fs::read(&file) {
                Ok(jpeg) => {
                    pictures.insert(file, Arc::new(jpeg));
                }
                Err(error) => {
                    failure.get_or_insert_with(|| {
                        format!("Couldn't read {}: {error}", file.display())
                    });
                }
            }
        }
        (pictures, failure)
    })
    .await
    .unwrap_or_else(|error| (HashMap::new(), Some(error.to_string())))
}

/// Each step's snapshot, its last attempt's, marked as the Evidence tab marks it: the matched
/// element, or the nearest ones where the flow stopped.
async fn read_snapshots(
    reader: Arc<dyn EvidenceReading>,
    files: Option<SessionEvidence>,
    run: RunViewState,
    events: Vec<ReplayEvent>,
) -> HashMap<(FlowId, StepPath), SnapshotPreview> {
    let Some(files) = files else {
        return HashMap::new();
    };
    let items = EvidenceItem::items(&files.files, &run);
    let mut snapshots = HashMap::new();
    for event in &events {
        let Some(step) = event.step() else { continue };
        let Some(item) = items
            .iter()
            .filter(|item| {
                item.kind == EvidenceItemKind::Snapshot
                    && item.flow_id.as_ref() == Some(&step.flow_id)
                    && item.step.as_ref() == Some(&step.path)
            })
            .max_by_key(|item| (item.attempt, item.is_divergence))
        else {
            continue;
        };
        let Ok(snapshot) = reader.snapshot(&item.file).await else {
            continue;
        };
        let definition = run.step(&step.path, &step.flow_id);
        let preview = if item.is_divergence {
            SnapshotPreview::with_nearest(&snapshot, &nearest(definition, &snapshot))
        } else {
            SnapshotPreview::new(&snapshot, definition)
        };
        snapshots.insert((step.flow_id.clone(), step.path.clone()), preview);
    }
    snapshots
}
