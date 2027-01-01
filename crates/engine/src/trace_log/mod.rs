//! A session's trace, as the agent's tools record it, into the session's log and folder.

use std::sync::Arc;

use crampet_agent_tools::TraceRecorder;
use crampet_primitives::CrampetError;

use crate::live_session::LiveSession;
use crate::session_event::SessionEvent;

/// A JPEG of the screen the action at an entry left; `None` when there's none to keep (a later
/// call moved the device on, a secret is on screen).
pub(crate) type Screen = Arc<
    dyn Fn(usize) -> std::pin::Pin<Box<dyn std::future::Future<Output = Option<Vec<u8>>> + Send>>
        + Send
        + Sync,
>;

/// Logs a trace's entries as they're recorded, once each and in order, and writes `trace.json`.
/// The Operator's events log after each tool call; the pipeline saves after each turn. After
/// logging actions it keeps a picture of the screen the last one left in `artifacts/walk~screens/`,
/// for the human's review of the walk, unless the device has moved on since.
///
/// The only way to the recorder's restart, so restarting it always resets `logged` with it.
pub(crate) struct TraceLog {
    pub(crate) recorder: Arc<TraceRecorder>,
    session: Arc<LiveSession>,
    screen: Option<Screen>,
    /// One flush at a time: two would log entries twice.
    state: tokio::sync::Mutex<Logged>,
}

#[derive(Default)]
struct Logged {
    entries: usize,
    /// Not reset by a restart: a rejected walk's pictures stay with its entries in the log.
    screens: usize,
}

impl TraceLog {
    pub(crate) fn new(
        recorder: Arc<TraceRecorder>,
        session: Arc<LiveSession>,
        screen: Option<Screen>,
    ) -> Self {
        Self {
            recorder,
            session,
            screen,
            state: tokio::sync::Mutex::new(Logged::default()),
        }
    }

    /// Logs what's new.
    pub(crate) async fn log(&self) -> Result<(), CrampetError> {
        self.flush(false).await
    }

    /// Logs what's new and writes `trace.json`, which costs the whole trace: once a turn, not
    /// once a tool call.
    pub(crate) async fn save(&self) -> Result<(), CrampetError> {
        self.flush(true).await
    }

    async fn flush(&self, writing: bool) -> Result<(), CrampetError> {
        let mut logged = self.state.lock().await;
        let trace = self.recorder.trace();
        let entries = trace.entries();
        // The screen now is the one the last new action left.
        let last_action = (logged.entries..entries.len())
            .rev()
            .find(|&index| matches!(entries[index], crampet_device::trace::Entry::Action(_)));
        while logged.entries < entries.len() {
            let index = logged.entries;
            // Counted before it's written: a log that can't be written fails the session anyway.
            logged.entries += 1;
            if let Some(event) = SessionEvent::trace(&entries[index]) {
                self.session.record(&event)?;
            }
            if Some(index) == last_action {
                self.keep_screen(index, &mut logged).await?;
            }
        }
        if writing {
            self.session.folder.write_trace(&trace)?;
        }
        Ok(())
    }

    /// The screen the action at `entry` left, as `walk~screens/<NNN>.jpg`.
    async fn keep_screen(&self, entry: usize, logged: &mut Logged) -> Result<(), CrampetError> {
        let Some(screen) = &self.screen else {
            return Ok(());
        };
        let Some(jpeg) = screen(entry).await else {
            return Ok(());
        };
        logged.screens += 1;
        let path = SessionEvent::walk_screen(u32::try_from(logged.screens).unwrap_or(u32::MAX));
        self.session.folder.write_artifact(&jpeg, &path)?;
        self.session
            .record(&SessionEvent::ArtifactCreated { path })?;
        Ok(())
    }

    /// Starts the trace over for a new recording; the log keeps the rejected one's entries.
    pub(crate) async fn restart(&self) {
        let mut logged = self.state.lock().await;
        self.recorder.restart();
        logged.entries = 0;
    }
}

#[cfg(test)]
mod tests;
