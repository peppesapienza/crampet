use std::collections::HashMap;
use std::time::{Duration, SystemTime};

use crampet_engine::SessionFrame;
use crampet_engine::session_event::{FlowRecord, LogLevel, StepRecord};
use crampet_engine::session_event::{SessionEntry, SessionEvent, SessionState};

use crampet_execution::{RunResultStatus, StepPath, StepStatus};
use crampet_primitives::{CrampetError, FlowId};

/// A finished run's events on one clock with its frame track, seeking by time: how a step is
/// timed, and why never by its start picture, is docs/09-macos-app.md, Replay (and 08 §3.1).
#[derive(Debug, Clone, PartialEq, Default)]
pub struct ReplayTimeline {
    start: Option<SystemTime>,
    duration: Duration,
    events: Vec<ReplayEvent>,
    /// By capture time.
    frames: Vec<SessionFrame>,
}

/// An event the replay lists and marks on its scrubber.
#[derive(Debug, Clone, PartialEq)]
pub struct ReplayEvent {
    /// The log entry it comes from: a step's is its result's, or its start's when it has none.
    pub seq: u64,
    /// From the timeline's start.
    pub at: Duration,
    pub kind: ReplayEventKind,
}

#[derive(Debug, Clone, PartialEq)]
pub enum ReplayEventKind {
    FlowStarted {
        flow_id: FlowId,
    },
    Step(ReplayStep),
    FlowFinished {
        result: FlowRecord,
    },
    /// A warning or an error the run logged.
    Log {
        level: LogLevel,
        message: String,
    },
    /// The session's terminal state.
    Ended {
        state: SessionState,
        error: Option<CrampetError>,
    },
}

#[derive(Debug, Clone, PartialEq)]
pub struct ReplayStep {
    pub flow_id: FlowId,
    pub path: StepPath,
    pub intent: String,
    /// When it ended, from the timeline's start: its start for a step that never did.
    pub until: Duration,
    /// `None` when the run stopped during it.
    pub result: Option<StepRecord>,
}

/// How an event shows on the scrubber.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Marker {
    Flow,
    Step,
    /// A step that passed with a warning or was skipped, a logged warning, a cancel.
    Warning,
    /// A step or flow that failed, a step the run stopped in, an error.
    Failure,
}

impl ReplayEvent {
    pub fn marker(&self) -> Marker {
        match &self.kind {
            ReplayEventKind::FlowStarted { .. } => Marker::Flow,
            ReplayEventKind::Step(step) => match &step.result {
                None => Marker::Failure,
                Some(result) => match result.status {
                    StepStatus::Failed => Marker::Failure,
                    StepStatus::Passed if result.warnings.is_empty() => Marker::Step,
                    StepStatus::Passed | StepStatus::Skipped => Marker::Warning,
                },
            },
            ReplayEventKind::FlowFinished { result } => match result.status {
                RunResultStatus::Passed => Marker::Flow,
                RunResultStatus::Flaky => Marker::Warning,
                RunResultStatus::Failed | RunResultStatus::Error => Marker::Failure,
            },
            ReplayEventKind::Log { level, .. } => {
                if *level == LogLevel::Error {
                    Marker::Failure
                } else {
                    Marker::Warning
                }
            }
            ReplayEventKind::Ended { state, .. } => match state {
                SessionState::Cancelled => Marker::Warning,
                SessionState::Error | SessionState::Abandoned => Marker::Failure,
                _ => Marker::Flow,
            },
        }
    }

    pub fn step(&self) -> Option<&ReplayStep> {
        match &self.kind {
            ReplayEventKind::Step(step) => Some(step),
            _ => None,
        }
    }
}

/// A step between its start entry and its result.
struct Started {
    seq: u64,
    flow_id: FlowId,
    path: StepPath,
    intent: String,
    at: SystemTime,
}

impl ReplayTimeline {
    /// `entries` in the log's order; `frames` as `Engine::frame_track` gives them. Before
    /// `runStarted` only warnings are replayed, so a session that ended before it has none.
    #[expect(
        clippy::too_many_lines,
        reason = "one pass over the log, each event's case in it"
    )]
    pub fn new(entries: &[SessionEntry], mut frames: Vec<SessionFrame>) -> Self {
        frames.sort_by_key(|frame| frame.at);
        let Some(run_start) = entries.iter().find_map(|entry| match entry.event {
            SessionEvent::RunStarted { .. } => Some(entry.at),
            _ => None,
        }) else {
            return Self::default();
        };
        let start = frames
            .first()
            .map_or(run_start, |frame| frame.at.min(run_start));
        let marked: HashMap<u64, SystemTime> = frames
            .iter()
            .filter_map(|frame| Some((frame.seq?, frame.at)))
            .collect();
        let mut timed: Vec<(u64, SystemTime, ReplayEventKind, Option<SystemTime>)> = Vec::new();
        let mut floor = start;
        let mut started: Option<Started> = None;
        // A step the run stopped in ends where the next event is.
        let flush = |started: &mut Option<Started>, floor: &mut SystemTime, timed: &mut Vec<_>| {
            if let Some(step) = started.take() {
                let at = step.at.max(*floor);
                *floor = at;
                timed.push((
                    step.seq,
                    at,
                    ReplayEventKind::Step(ReplayStep {
                        flow_id: step.flow_id,
                        path: step.path,
                        intent: step.intent,
                        until: Duration::ZERO,
                        result: None,
                    }),
                    Some(at),
                ));
            }
        };
        // The run's warnings from before it started (a flow's lint) show at its start.
        let replayed = entries.iter().filter(|entry| {
            entry.at >= run_start || matches!(entry.event, SessionEvent::Log { .. })
        });
        for entry in replayed {
            match &entry.event {
                SessionEvent::RunStepStarted {
                    path,
                    flow_id,
                    intent,
                } => {
                    flush(&mut started, &mut floor, &mut timed);
                    started = Some(Started {
                        seq: entry.seq,
                        flow_id: flow_id.clone(),
                        path: path.clone(),
                        intent: intent.clone(),
                        at: entry.at,
                    });
                }
                SessionEvent::RunStepResult { step } => {
                    let begun =
                        started.take_if(|s| s.path == step.path && s.flow_id == step.flow_id);
                    flush(&mut started, &mut floor, &mut timed);
                    let end = marked
                        .get(&entry.seq)
                        .copied()
                        .unwrap_or(entry.at)
                        .max(floor);
                    let took = Duration::from_millis(step.duration_ms.max(0).cast_unsigned());
                    let logged_start = begun.as_ref().map_or(floor, |s| s.at);
                    let at = end
                        .checked_sub(took)
                        .unwrap_or(end)
                        .max(floor)
                        .max(logged_start)
                        .min(end);
                    let intent = begun.as_ref().map_or_default(|s| s.intent.clone());
                    timed.push((
                        entry.seq,
                        at,
                        ReplayEventKind::Step(ReplayStep {
                            flow_id: step.flow_id.clone(),
                            path: step.path.clone(),
                            intent,
                            until: Duration::ZERO,
                            result: Some(step.clone()),
                        }),
                        Some(end),
                    ));
                    floor = end;
                }
                event => {
                    let kind = match event {
                        SessionEvent::RunFlowStarted { flow_id } => ReplayEventKind::FlowStarted {
                            flow_id: flow_id.clone(),
                        },
                        SessionEvent::RunFlowFinished { result } => ReplayEventKind::FlowFinished {
                            result: result.clone(),
                        },
                        SessionEvent::Log { level, message }
                            if matches!(level, LogLevel::Warning | LogLevel::Error) =>
                        {
                            ReplayEventKind::Log {
                                level: *level,
                                message: message.clone(),
                            }
                        }
                        SessionEvent::StateChanged { state, error } if state.is_terminal() => {
                            ReplayEventKind::Ended {
                                state: *state,
                                error: error.clone(),
                            }
                        }
                        _ => continue,
                    };
                    flush(&mut started, &mut floor, &mut timed);
                    let at = entry.at.max(floor);
                    floor = at;
                    timed.push((entry.seq, at, kind, None));
                }
            }
        }
        flush(&mut started, &mut floor, &mut timed);
        let offset = |at: SystemTime| at.duration_since(start).unwrap_or_default();
        let end = frames.last().map_or(floor, |frame| frame.at.max(floor));
        let events = timed
            .into_iter()
            .map(|(seq, at, mut kind, until)| {
                if let (ReplayEventKind::Step(step), Some(until)) = (&mut kind, until) {
                    step.until = offset(until);
                }
                ReplayEvent {
                    seq,
                    at: offset(at),
                    kind,
                }
            })
            .collect();
        Self {
            start: Some(start),
            duration: offset(end),
            events,
            frames,
        }
    }

    pub fn is_empty(&self) -> bool {
        self.events.is_empty()
    }

    /// When the timeline starts: the run's start, or its first picture if that's earlier.
    pub fn start(&self) -> Option<SystemTime> {
        self.start
    }

    pub fn duration(&self) -> Duration {
        self.duration
    }

    pub fn events(&self) -> &[ReplayEvent] {
        &self.events
    }

    /// By capture time; empty for a session that recorded no track.
    pub fn frames(&self) -> &[SessionFrame] {
        &self.frames
    }

    pub fn has_frames(&self) -> bool {
        !self.frames.is_empty()
    }

    /// The picture the screen showed at `at`: the latest captured by then (§3.1), or the first
    /// one before the track began.
    pub fn frame_at(&self, at: Duration) -> Option<&SessionFrame> {
        let start = self.start?;
        let moment = start + at;
        let after = self.frames.partition_point(|frame| frame.at <= moment);
        self.frames.get(after.saturating_sub(1))
    }

    /// The picture taken for `step`'s end, else the one showing then: its thumbnail.
    pub fn thumbnail(&self, event: &ReplayEvent) -> Option<&SessionFrame> {
        let step = event.step()?;
        if step.result.is_some()
            && let Some(frame) = self.frames.iter().find(|f| f.seq == Some(event.seq))
        {
            return Some(frame);
        }
        self.frame_at(step.until)
    }

    /// The last event at or before `at`.
    pub fn event_at(&self, at: Duration) -> Option<usize> {
        self.events
            .partition_point(|event| event.at <= at)
            .checked_sub(1)
    }

    /// The step the playhead is in at `at`, or the last one before it: the one the inspector
    /// shows.
    pub fn step_at(&self, at: Duration) -> Option<usize> {
        let last = self.event_at(at)?;
        self.events[..=last]
            .iter()
            .rposition(|event| event.step().is_some())
    }
}
