//! A running session's device as frames, for the app's live mirror (D62).

use std::sync::{Arc, Weak};
use std::time::Duration;

use crampet_device::ScreenFrames;
use crampet_primitives::error::Code;
use crampet_primitives::{CrampetError, SessionId};

use crate::Engine;
use crate::started::Entry;

/// How long a mirror waits for a run to notice that its driver stopped: the failing flow still
/// takes its evidence first (D86).
const REPLACEMENT_LIMIT: Duration = Duration::from_secs(30);

impl Engine {
    /// The device frames of a session this engine started. Starting them waits for the
    /// session's device and polls it; the stream ends, without an error, once the session's
    /// driver has stopped. See docs/08-interfaces.md §3. `INVALID_ARGS` for a session this engine
    /// didn't start, or a `rate` or `scale` out of range (`ScreenFrames::DEFAULT_RATE` and
    /// `DEFAULT_SCALE` are the app's).
    pub fn screen_frames(
        &self,
        session: &SessionId,
        rate: f64,
        scale: f64,
    ) -> Result<ScreenFrames, CrampetError> {
        match self.started().get(session) {
            Some(Entry::Running(running)) => {
                // Weak, so a mirror left open doesn't keep the session alive once it has ended
                // (#121).
                let running = Arc::downgrade(&running);
                let recorded = Weak::clone(&running);
                let frames = ScreenFrames::new(rate, scale, move || {
                    let running = running.upgrade();
                    async move {
                        Ok(match running {
                            Some(running) => running.wait_for_device().await,
                            None => None,
                        })
                    }
                })?;
                Ok(frames
                    .awaiting_replacement(REPLACEMENT_LIMIT)
                    .tapped(move |frame| {
                        if let Some(recorded) = recorded.upgrade() {
                            recorded.tap_frame(frame);
                        }
                    }))
            }
            // Its driver has stopped with it.
            Some(Entry::Ended(_)) => ScreenFrames::new(rate, scale, || async { Ok(None) }),
            None => Err(CrampetError::new(
                Code::InvalidArguments,
                format!("This engine didn't start the session {session}"),
            )),
        }
    }
}
