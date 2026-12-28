//! A session's screen, recorded as a frame track for its replay (D81): the live mirror's capture
//! (`ScreenFrames`), written through persistence. See docs/08-interfaces.md §3.1.

use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, SystemTime};

use crampet_device::{DeviceFrame, ScreenFrames};
use crampet_persistence::{FrameTrack, TrackedFrame};
use crampet_primitives::CrampetError;
use crampet_primitives::error::Code;
use tokio::sync::mpsc;
use tokio::task::JoinHandle;
use tokio::time::{Instant, sleep_until, timeout};

use crate::Recording;

/// How often a recording takes pictures of its own.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Pace {
    /// `Recording::Steps`.
    Steps,
    /// `Recording::Continuous`.
    Continuous,
}

impl Pace {
    /// How long without a frame before the recording captures one.
    fn idle(self) -> Duration {
        match self {
            // So a long wait still shows progress.
            Self::Steps => Duration::from_secs(5),
            Self::Continuous => Recorder::TICK,
        }
    }
}

impl Recording {
    /// The pace it records at; `None` when it doesn't record.
    pub(crate) fn pace(self) -> Option<Pace> {
        match self {
            Self::Off => None,
            Self::Steps => Some(Pace::Steps),
            Self::Continuous => Some(Pace::Continuous),
        }
    }
}

/// The newest frame the recording has seen, its own or a mirror's: what a step's start keeps.
/// A mirror's are taken rather than captured again, as two readers polling would share the ~10
/// captures a second the driver has (spike #134).
#[derive(Debug, Default)]
struct Latest(Mutex<Option<(DeviceFrame, Instant)>>);

impl Latest {
    fn offer(&self, frame: &DeviceFrame) {
        let mut latest = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        if latest
            .as_ref()
            .is_none_or(|(kept, _)| kept.captured_at < frame.captured_at)
        {
            *latest = Some((frame.clone(), Instant::now()));
        }
    }

    fn get(&self) -> Option<DeviceFrame> {
        let latest = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        latest.as_ref().map(|(frame, _)| frame.clone())
    }

    /// The newest frame, if it was captured after `than` and arrived less than `age` ago.
    fn newer(&self, than: SystemTime, age: Duration) -> Option<DeviceFrame> {
        let latest = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        latest
            .as_ref()
            .filter(|(frame, arrived)| frame.captured_at > than && arrived.elapsed() < age)
            .map(|(frame, _)| frame.clone())
    }
}

/// A step's start or end, to keep a frame for.
#[derive(Debug)]
struct Mark {
    seq: u64,
    /// A start's picture, taken already; `None` to capture one, as every result does.
    frame: Option<DeviceFrame>,
}

/// Records until stopped. Frames are written as they come, so a session that's cancelled or
/// dies keeps the ones it had.
#[derive(Debug)]
pub(crate) struct Recorder {
    marks: mpsc::UnboundedSender<Mark>,
    latest: Arc<Latest>,
    /// Marks sent that have no line yet.
    unframed: Arc<AtomicUsize>,
    /// `false` when the device can't show its screen, so there's no track to miss anything.
    recording: JoinHandle<Result<bool, CrampetError>>,
}

impl Recorder {
    /// How often it takes a frame: a mirror's newest, which costs no capture, else its own once
    /// its pace's idle time is up.
    const TICK: Duration = Duration::from_millis(250);
    /// Of the screen's pixels, as the mirror in the inspector (~23 KB a frame).
    pub(crate) const SCALE: f64 = 0.33;
    /// How long `stop` waits for the frame in flight.
    const STOP_LIMIT: Duration = Duration::from_secs(2);

    pub(crate) fn start(frames: ScreenFrames, track: FrameTrack, pace: Pace) -> Self {
        let (marks, marked) = mpsc::unbounded_channel();
        let latest = Arc::new(Latest::default());
        let unframed = Arc::new(AtomicUsize::new(0));
        let recording = Capturing {
            pace,
            frames,
            latest: Arc::clone(&latest),
            unframed: Arc::clone(&unframed),
            track,
            current: None,
            previous: None,
            left: None,
            failed: false,
            looked: SystemTime::UNIX_EPOCH,
        };
        // It records beside the session's own work, which it mustn't hold up; `stop` joins it.
        let recording = tokio::spawn(recording.run(marked));
        Self {
            marks,
            latest,
            unframed,
            recording,
        }
    }

    /// A frame a mirror captured.
    pub(crate) fn tap(&self, frame: &DeviceFrame) {
        self.latest.offer(frame);
    }

    /// The step numbered `seq` in the log is starting: keeps a frame from before it acts, the
    /// newest there is or, at `Pace::Steps`, the one of the last result. A capture now could come
    /// after, as the run doesn't wait for it.
    pub(crate) fn mark_start(&self, seq: u64) {
        let frame = self.latest.get();
        self.mark(Mark { seq, frame });
    }

    /// The step's result is in: keeps a frame of the screen it left.
    pub(crate) fn mark_result(&self, seq: u64) {
        self.mark(Mark { seq, frame: None });
    }

    fn mark(&self, mark: Mark) {
        self.unframed.fetch_add(1, Ordering::SeqCst);
        // Gone only when recording has given up.
        let _ = self.marks.send(mark);
    }

    /// Keeps a last frame and those still marked, then stops. Returns how many marks got no
    /// frame. `STORAGE_FAILED` when the track couldn't be written.
    pub(crate) async fn stop(mut self) -> Result<usize, CrampetError> {
        drop(self.marks);
        if let Ok(recorded) = timeout(Self::STOP_LIMIT, &mut self.recording).await {
            let records = recorded.unwrap_or_else(|error| {
                Err(CrampetError::new(
                    Code::Internal,
                    format!("The screen recording stopped: {error}"),
                ))
            })?;
            if !records {
                return Ok(0);
            }
        } else {
            self.recording.abort();
        }
        Ok(self.unframed.load(Ordering::SeqCst))
    }
}

/// A picture written to the track.
struct Picture {
    file: String,
    jpeg: Vec<u8>,
    captured_at: SystemTime,
}

/// The recording's task.
struct Capturing {
    pace: Pace,
    frames: ScreenFrames,
    latest: Arc<Latest>,
    unframed: Arc<AtomicUsize>,
    track: FrameTrack,
    /// The picture of the latest moment written, and one before it: a step's start may name
    /// either again.
    current: Option<Picture>,
    previous: Option<Picture>,
    /// The frame captured for the last result, which may still have been on its way when the
    /// next step started.
    left: Option<DeviceFrame>,
    /// The last capture failed, so a result still waiting has none on its way: its driver may
    /// be starting again.
    failed: bool,
    /// When the last frame taken at a tick or for a result was captured.
    looked: SystemTime,
}

impl Capturing {
    async fn run(mut self, mut marks: mpsc::UnboundedReceiver<Mark>) -> Result<bool, CrampetError> {
        let mut next = Instant::now();
        // When it captures, unless something else has by then.
        let mut due = next;
        // The marks that need a capture, held past one that fails.
        let mut waiting = Vec::new();
        loop {
            let mut arrived = Vec::new();
            let stopped = tokio::select! {
                biased;
                mark = marks.recv() => mark.map(|mark| arrived.push(mark)).is_none(),
                () = sleep_until(next) => false,
            };
            while let Ok(mark) = marks.try_recv() {
                arrived.push(mark);
            }
            for mark in arrived {
                match mark.frame {
                    // At `Steps` the picture there is may be seconds old, so behind a result
                    // whose capture is coming it shares that one.
                    Some(frame)
                        if waiting.is_empty() || self.failed || self.pace == Pace::Continuous =>
                    {
                        let left = self.left.clone();
                        let newer = left.filter(|left| left.captured_at > frame.captured_at);
                        self.keep(&newer.unwrap_or(frame), &[mark.seq])?;
                    }
                    _ => waiting.push(mark.seq),
                }
            }
            if waiting.is_empty() && !stopped && Instant::now() < next {
                continue;
            }
            let ticked = Instant::now();
            next = ticked + Recorder::TICK;
            // A result and the last frame take a capture of their own.
            let tapped = (waiting.is_empty() && !stopped)
                .then(|| self.latest.newer(self.looked, Recorder::TICK))
                .flatten();
            let frame = if let Some(frame) = tapped {
                frame
            } else if waiting.is_empty() && !stopped && Instant::now() < due {
                continue;
            } else {
                match self.frames.capture().await {
                    Ok(Some(frame)) => {
                        self.latest.offer(&frame);
                        frame
                    }
                    // No device, or one that can't show its screen.
                    Ok(None)
                    | Err(CrampetError {
                        code: Code::Unsupported,
                        ..
                    }) => return Ok(false),
                    // A failed frame is skipped, as the mirror's are.
                    Err(_) if stopped => return Ok(true),
                    Err(_) => {
                        self.failed = true;
                        continue;
                    }
                }
            };
            self.failed = false;
            // From the tick, as a capture's own time would otherwise halve the continuous pace.
            due = ticked + self.pace.idle();
            self.looked = frame.captured_at;
            self.keep(&frame, &waiting)?;
            if !waiting.is_empty() {
                waiting.clear();
                self.left = Some(frame);
            }
            if stopped {
                return Ok(true);
            }
        }
    }

    /// A line for each mark, or one when the screen changed; a new picture only when it's
    /// neither of the two kept.
    fn keep(&mut self, frame: &DeviceFrame, marked: &[u64]) -> Result<(), CrampetError> {
        let at = frame.captured_at;
        let changed = self
            .current
            .as_ref()
            .is_none_or(|current| current.jpeg != frame.jpeg);
        let known = [&self.current, &self.previous]
            .into_iter()
            .flatten()
            .find(|picture| picture.jpeg == frame.jpeg)
            .map(|picture| picture.file.clone());
        let is_new = known.is_none();
        let file = match known {
            Some(file) => file,
            None => self.track.add_picture(&frame.jpeg)?,
        };
        let picture = Picture {
            file: file.clone(),
            jpeg: frame.jpeg.clone(),
            captured_at: at,
        };
        if self
            .current
            .as_ref()
            .is_none_or(|current| current.captured_at <= at)
        {
            let replaced = self.current.replace(picture);
            if changed {
                self.previous = replaced;
            }
        } else if is_new {
            self.previous = Some(picture);
        }
        let lines = marked
            .iter()
            .map(|seq| Some(*seq))
            .chain((marked.is_empty() && changed).then_some(None));
        for seq in lines {
            #[expect(
                clippy::cast_possible_truncation,
                clippy::cast_sign_loss,
                reason = "a screen's size in pixels"
            )]
            self.track.append(&TrackedFrame {
                at,
                file: file.clone(),
                width: frame.size.width.round() as u32,
                height: frame.size.height.round() as u32,
                seq,
            })?;
        }
        self.unframed.fetch_sub(marked.len(), Ordering::SeqCst);
        Ok(())
    }
}

#[cfg(test)]
mod tests;
