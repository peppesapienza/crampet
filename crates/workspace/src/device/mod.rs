//! `Workspace/Device`: a session's device as the live mirror shows it (D62).

mod frame_rate;
mod mirror;
mod replay;

use async_trait::async_trait;
use crampet_device::DeviceFrame;
use crampet_primitives::{CrampetError, SessionId};
use tokio::sync::mpsc;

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

/// A device's frames as they come; dropping it stops the capture.
#[derive(Debug)]
pub struct DeviceFrames {
    receiver: mpsc::UnboundedReceiver<Result<DeviceFrame, CrampetError>>,
}

/// Where a [`DeviceFrames`] gets its frames: a frame sent after the reader dropped the stream is
/// refused, which is how a producer knows to stop.
pub type FrameSender = mpsc::UnboundedSender<Result<DeviceFrame, CrampetError>>;

impl DeviceFrames {
    pub fn channel() -> (FrameSender, Self) {
        let (sender, receiver) = mpsc::unbounded_channel();
        (sender, Self { receiver })
    }

    /// The next frame; `None` once the device is gone.
    pub async fn next(&mut self) -> Option<Result<DeviceFrame, CrampetError>> {
        self.receiver.recv().await
    }
}
