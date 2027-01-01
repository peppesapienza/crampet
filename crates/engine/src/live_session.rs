//! A session this engine runs, its event log and its followers.

use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::SystemTime;

use crampet_agents::AgentRole;
use crampet_agents::claude_code::Content;
use crampet_device::{DeviceFrame, ScreenFrames, UiDriver};
use crampet_execution::RunResult;
use crampet_persistence::{EventLog, SessionFolder, SessionLock};
use crampet_primitives::{CrampetError, SecretRedaction, SessionId};
use tokio::sync::{mpsc, watch};

use crate::recording::{Pace, Recorder};
use crate::session_event::{LogLevel, SessionEntry, SessionEvent};

/// A session this engine runs: a run, an authoring or a heal one. Every event is appended to
/// `events.ndjson`, then handed to each live stream. A stream replays the file from where it
/// asks, then follows, and ends once the session has: after its terminal state change, and a
/// run's index written.
///
/// One writer: the session's pipeline records its events one after another, then calls `end`.
pub(crate) struct LiveSession {
    pub(crate) id: SessionId,
    pub(crate) folder: SessionFolder,
    log: EventLog<SessionEvent>,
    /// Appending and handing out happen under it, as on the Swift actor, so a stream that joins
    /// gets every entry once.
    state: Mutex<State>,
    cancel: watch::Sender<bool>,
    ended: watch::Sender<bool>,
    device: watch::Sender<DeviceState>,
    recorder: Mutex<Option<Recorder>>,
    /// The last driver up, which the recording reads: its last frame is taken after
    /// `device_stopped`.
    recorded_driver: Arc<Mutex<Option<Arc<dyn UiDriver>>>>,
}

/// Where the session's driver is, for `Engine::screen_frames`.
enum DeviceState {
    Pending,
    Up(Arc<dyn UiDriver>),
    Stopped,
}

struct State {
    /// Held until `end`, so a reader can tell this session from one whose process died
    /// (ADR-0016).
    lock: SessionLock,
    /// `None` once the session has ended.
    followers: Option<Vec<Follower>>,
}

struct Follower {
    sender: mpsc::UnboundedSender<Result<SessionEntry, CrampetError>>,
    /// The number of the next entry it wants: one it already has isn't sent again.
    next: u64,
}

/// A session's entries as they come: what `Engine::events` returns. It ends after the session's
/// terminal entry, or with the error that kept it from reading or recording one. Dropping it
/// stops following.
#[derive(Debug)]
pub struct EventStream {
    receiver: mpsc::UnboundedReceiver<Result<SessionEntry, CrampetError>>,
}

impl EventStream {
    pub(crate) fn new() -> (
        mpsc::UnboundedSender<Result<SessionEntry, CrampetError>>,
        Self,
    ) {
        let (sender, receiver) = mpsc::unbounded_channel();
        (sender, Self { receiver })
    }

    /// One that ends with `error` at once.
    pub(crate) fn failed(error: CrampetError) -> Self {
        let (sender, stream) = Self::new();
        let _ = sender.send(Err(error));
        stream
    }

    /// The next entry; `None` once the stream has ended.
    pub async fn next(&mut self) -> Option<Result<SessionEntry, CrampetError>> {
        self.receiver.recv().await
    }

    /// Every entry to the end, or the error that ended it early.
    pub async fn collect(mut self) -> Result<Vec<SessionEntry>, CrampetError> {
        let mut entries = Vec::new();
        while let Some(entry) = self.next().await {
            entries.push(entry?);
        }
        Ok(entries)
    }
}

impl LiveSession {
    /// Takes the session's lock, then opens its log, redacting `redaction`'s secrets from every
    /// event (D43). `STORAGE_FAILED` when the lock or the log can't be created.
    pub(crate) fn new(
        id: SessionId,
        folder: SessionFolder,
        redaction: SecretRedaction,
    ) -> Result<Self, CrampetError> {
        let lock = SessionLock::take(&folder.lock())?;
        let log = EventLog::open(folder.events(), redaction)?;
        Ok(Self {
            id,
            folder,
            log,
            state: Mutex::new(State {
                lock,
                followers: Some(Vec::new()),
            }),
            cancel: watch::channel(false).0,
            ended: watch::channel(false).0,
            device: watch::channel(DeviceState::Pending).0,
            recorder: Mutex::new(None),
            recorded_driver: Arc::default(),
        })
    }

    fn state(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }

    // The agents' narration: a log that can't be written fails the session at its next state
    // change.

    /// The agent of `role` started on `model` (D12).
    pub(crate) fn agent_started(&self, role: AgentRole, model: &str) {
        let _ = self.record(&SessionEvent::AgentStarted {
            role: role.as_str().to_owned(),
            model: model.to_owned(),
        });
    }

    /// What it says: each block of text with anything in it.
    pub(crate) fn agent_said(&self, role: AgentRole, contents: &[Content]) {
        for content in contents {
            if let Content::Text(text) = content
                && !text.trim().is_empty()
            {
                let _ = self.record(&SessionEvent::AgentSaid {
                    role: role.as_str().to_owned(),
                    text: text.clone(),
                });
            }
        }
    }

    /// What one `claude` invocation spent.
    pub(crate) fn agent_spent(&self, role: AgentRole, turns: i64, cost_usd: f64) {
        let _ = self.record(&SessionEvent::AgentSpent {
            role: role.as_str().to_owned(),
            turns,
            cost_usd,
        });
    }

    /// Writes the evidence of a flow's `attempt` to the session's folder and logs each file (D30).
    pub(crate) fn record_evidence(
        &self,
        result: &RunResult,
        attempt: u32,
    ) -> Result<(), CrampetError> {
        let evidence = result.evidence_files(attempt);
        self.folder.write_evidence(&evidence)?;
        for file in evidence {
            self.record(&SessionEvent::ArtifactCreated { path: file.path })?;
        }
        Ok(())
    }

    /// Appends `event` and hands the entry to the followers. `STORAGE_FAILED` when the log can't
    /// be written.
    pub(crate) fn record(&self, event: &SessionEvent) -> Result<SessionEntry, CrampetError> {
        if let SessionEvent::StateChanged {
            error: Some(error), ..
        }
        | SessionEvent::AuthoringStateChanged {
            error: Some(error), ..
        }
        | SessionEvent::HealStateChanged {
            error: Some(error), ..
        } = event
        {
            // The event keeps only code, message and hint; the log keeps where it came from.
            let error = self.log.redacting(&format!("{error:#}"));
            tracing::warn!("session {} failed: {error}", self.id);
        }
        let mut state = self.state();
        let entry = self.log.append(event, SystemTime::now())?;
        if let Some(recorder) = self.recorder().as_ref() {
            match event {
                SessionEvent::RunStepStarted { .. } => recorder.mark_start(entry.seq),
                SessionEvent::RunStepResult { .. } => recorder.mark_result(entry.seq),
                _ => {}
            }
        }
        if let Some(followers) = state.followers.as_mut() {
            followers.retain_mut(|follower| {
                if entry.seq < follower.next {
                    return true;
                }
                follower.next = entry.seq + 1;
                follower.sender.send(Ok(entry.clone())).is_ok()
            });
        }
        Ok(entry)
    }

    fn recorder(&self) -> MutexGuard<'_, Option<Recorder>> {
        self.recorder.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// A frame a mirror captured: kept only while the session records.
    pub(crate) fn tap_frame(&self, frame: &DeviceFrame) {
        if let Some(recorder) = self.recorder().as_ref() {
            recorder.tap(frame);
        }
    }

    /// Records the session's screen into its frame track until `stop_recording`, with a frame
    /// for each step's start and end that `record` logs. Called once a driver is up; a later
    /// `device_up` moves it to the new one.
    pub(crate) fn start_recording(&self, pace: Pace) -> Result<(), CrampetError> {
        let driver = Arc::clone(&self.recorded_driver);
        let frames = ScreenFrames::new(ScreenFrames::DEFAULT_RATE, Recorder::SCALE, move || {
            let driver = driver
                .lock()
                .unwrap_or_else(PoisonError::into_inner)
                .clone();
            async move { Ok(driver) }
        })?;
        *self.recorder() = Some(Recorder::start(frames, self.folder.frame_track(), pace));
        Ok(())
    }

    /// Stops the recording, if any, before the driver it reads stops. A track that couldn't be
    /// written, or lacks a step's frame, is a warning: it's evidence, not the session's result.
    pub(crate) async fn stop_recording(&self) {
        let recorder = self.recorder().take();
        let Some(recorder) = recorder else {
            return;
        };
        let message = match recorder.stop().await {
            Ok(0) => return,
            Ok(unframed) => {
                let message = format!("The frame track has no picture for {unframed} step mark(s)");
                tracing::warn!("session {}: {message}", self.id);
                message
            }
            Err(error) => {
                let logged = self.log.redacting(&format!("{error:#}"));
                tracing::warn!("session {}: {logged}", self.id);
                error.message
            }
        };
        // A log that can't be written fails the session at its end.
        let _ = self.record(&SessionEvent::Log {
            level: LogLevel::Warning,
            message,
        });
    }

    /// Closes the log, lets go of the lock, then ends the followers' streams, with `error` when
    /// the end couldn't be recorded. A stream that has ended means the lock is free, and the end
    /// is on disk before the lock is (ADR-0016).
    pub(crate) fn end(&self, error: Option<&CrampetError>) {
        let mut state = self.state();
        let ending = state.followers.take().unwrap_or_default();
        // A failed sync can lose only what a power cut would.
        let _ = self.log.close();
        state.lock.release();
        drop(state);
        tracing::debug!(session = %self.id, failed = error.is_some(), "session released");
        for follower in ending {
            if let Some(error) = error {
                let _ = follower.sender.send(Err(error.clone()));
            }
        }
        self.ended.send_replace(true);
    }

    /// The session's entries from number `seq` on: those in the log now, then each one as it's
    /// recorded, until the terminal one.
    pub(crate) fn events(&self, seq: u64) -> EventStream {
        let mut state = self.state();
        let (sender, stream) = EventStream::new();
        let logged = match EventLog::<SessionEvent>::entries(&self.folder.events(), seq) {
            Ok(logged) => logged,
            Err(error) => {
                let _ = sender.send(Err(error));
                return stream;
            }
        };
        let next = seq.max(logged.last().map_or(0, |entry| entry.seq) + 1);
        for entry in logged {
            let _ = sender.send(Ok(entry));
        }
        // An ended session has all its entries in the file: dropping the sender ends the stream.
        if let Some(followers) = state.followers.as_mut() {
            followers.push(Follower { sender, next });
        }
        stream
    }

    pub(crate) fn device_up(&self, driver: Arc<dyn UiDriver>) {
        *self
            .recorded_driver
            .lock()
            .unwrap_or_else(PoisonError::into_inner) = Some(Arc::clone(&driver));
        self.device.send_replace(DeviceState::Up(driver));
    }

    /// The driver is being started again: `wait_for_device` waits for the next `device_up`.
    pub(crate) fn device_restarting(&self) {
        self.device.send_replace(DeviceState::Pending);
    }

    pub(crate) fn device_stopped(&self) {
        self.device.send_replace(DeviceState::Stopped);
    }

    /// The session's driver once it is up, waiting for it; `None` if it stopped or the session
    /// ended without it.
    pub(crate) async fn wait_for_device(&self) -> Option<Arc<dyn UiDriver>> {
        let mut device = self.device.subscribe();
        let mut ended = self.ended.subscribe();
        tokio::select! {
            _ = device.wait_for(|device| !matches!(device, DeviceState::Pending)) => {}
            _ = ended.wait_for(|ended| *ended) => {}
        }
        match &*self.device.borrow() {
            DeviceState::Up(driver) => Some(Arc::clone(driver)),
            DeviceState::Pending | DeviceState::Stopped => None,
        }
    }

    /// Asks the session's work to stop; `wait_until_ended` waits for it.
    pub(crate) fn request_cancel(&self) {
        self.cancel.send_replace(true);
    }

    /// Resolves once `request_cancel` has been called.
    pub(crate) fn cancelled(&self) -> watch::Receiver<bool> {
        self.cancel.subscribe()
    }

    /// Returns once `end` has run.
    pub(crate) async fn wait_until_ended(&self) {
        let mut ended = self.ended.subscribe();
        let _ = ended.wait_for(|ended| *ended).await;
    }
}
