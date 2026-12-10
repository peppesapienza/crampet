//! `Workspace/Device`: a session's device as the live mirror shows it (D62).

mod frame_rate;
mod mirror;
mod replay;

use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use async_trait::async_trait;
use crampet_device::DeviceFrame;
use crampet_primitives::{CrampetError, SessionId};
use tokio::sync::watch;

pub use frame_rate::FrameRate;
pub use mirror::{DeviceMirrorModel, MirrorPhase, MirrorStop};
pub use replay::FrameReplay;

/// What the app needs from #308's `Engine::screen_frames`: a session's device as frames (D62).
/// Previews and tests use [`FrameReplay`].
#[async_trait]
pub trait DeviceStreaming: Send + Sync + std::fmt::Debug {
    /// The frames of `session`'s device, `scale` of its pixels. Reading waits for the device and
    /// polls it only while it runs; the stream ends without an error once the device is gone.
    /// Fails with `INVALID_ARGS` for a session this engine didn't start.
    async fn frames(&self, session: &SessionId, scale: f64) -> Result<DeviceFrames, CrampetError>;
}

/// A device's frames as they come; dropping it stops the capture. Only the newest frame waits
/// to be read, as Engine's do: a reader that falls behind skips to what the device shows now.
#[derive(Debug)]
pub struct DeviceFrames {
    slot: Arc<Mutex<Slot>>,
    /// Marked at every send; closed once every sender is gone.
    sent: watch::Receiver<()>,
}

/// Where a [`DeviceFrames`] gets its frames: a frame sent after the reader dropped the stream is
/// refused, which is how a producer knows to stop.
#[derive(Debug, Clone)]
pub struct FrameSender {
    slot: Arc<Mutex<Slot>>,
    sent: Arc<watch::Sender<()>>,
}

/// What's waiting to be read: the failure apart from the frame, so it doesn't replace the last
/// picture of the device.
#[derive(Debug, Default)]
struct Slot {
    frame: Option<DeviceFrame>,
    failure: Option<CrampetError>,
}

impl Slot {
    fn take(&mut self) -> Option<Result<DeviceFrame, CrampetError>> {
        match self.frame.take() {
            Some(frame) => Some(Ok(frame)),
            None => self.failure.take().map(Err),
        }
    }
}

/// The reader is gone.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct FramesDropped;

impl FrameSender {
    /// Puts a frame in place of the one not read yet, or the failure that ends the stream.
    pub fn send(&self, frame: Result<DeviceFrame, CrampetError>) -> Result<(), FramesDropped> {
        if self.sent.is_closed() {
            return Err(FramesDropped);
        }
        {
            let mut slot = lock(&self.slot);
            match frame {
                Ok(frame) => slot.frame = Some(frame),
                Err(failure) => slot.failure = Some(failure),
            }
        }
        self.sent.send(()).map_err(|_| FramesDropped)
    }

    /// Returns once the reader has dropped the stream.
    pub async fn closed(&self) {
        self.sent.closed().await;
    }
}

impl DeviceFrames {
    pub fn channel() -> (FrameSender, Self) {
        let slot = Arc::new(Mutex::new(Slot::default()));
        let (sender, sent) = watch::channel(());
        let frames = Self {
            slot: Arc::clone(&slot),
            sent,
        };
        let sender = FrameSender {
            slot,
            sent: Arc::new(sender),
        };
        (sender, frames)
    }

    /// The newest frame; `None` once the device is gone.
    pub async fn next(&mut self) -> Option<Result<DeviceFrame, CrampetError>> {
        loop {
            if let Some(next) = lock(&self.slot).take() {
                return Some(next);
            }
            if self.sent.changed().await.is_err() {
                // The last send can race the last sender's drop.
                return lock(&self.slot).take();
            }
        }
    }
}

/// Nothing panics while holding the slot, so a poisoned lock still holds a whole one.
fn lock(slot: &Mutex<Slot>) -> MutexGuard<'_, Slot> {
    slot.lock().unwrap_or_else(PoisonError::into_inner)
}
