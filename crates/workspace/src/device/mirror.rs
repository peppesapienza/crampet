//! `DeviceMirrorModel.swift`.

use std::sync::Arc;

use crampet_device::DeviceFrame;
use crampet_primitives::{CrampetError, SessionId, Size};
use tokio::sync::Notify;

use super::{DeviceStreaming, FrameRate};

#[derive(Debug, Clone, PartialEq)]
pub enum MirrorPhase {
    /// Before the first frame: the session is still building or booting.
    Waiting,
    Live,
    /// The viewer stopped it (hidden, or another mirror took over); the last frame stays.
    Stopped,
    /// The device is gone: the session ended.
    Ended,
    /// No stream for this session: another process runs it, or the driver is lost.
    Unavailable(CrampetError),
}

/// Stops a `mirror` under way, from the view that hides it: Swift cancels the view's task.
#[derive(Debug, Clone, Default)]
pub struct MirrorStop(Arc<Notify>);

impl MirrorStop {
    pub fn stop(&self) {
        self.0.notify_waiters();
    }
}

/// A session's device as the live mirror shows it (D62): follows `DeviceStreaming` and keeps
/// the newest frame. Each mirror has its own model, as each asks for its own scale.
#[derive(Debug)]
pub struct DeviceMirrorModel {
    phase: MirrorPhase,
    /// The newest frame, as JPEG.
    jpeg: Option<Vec<u8>>,
    /// The newest frame's size in pixels.
    pixel_size: Option<Size>,
    rate: FrameRate,
    devices: Arc<dyn DeviceStreaming>,
    session: Option<SessionId>,
    stop: MirrorStop,
}

impl DeviceMirrorModel {
    pub fn new(devices: Arc<dyn DeviceStreaming>) -> Self {
        Self {
            phase: MirrorPhase::Waiting,
            jpeg: None,
            pixel_size: None,
            rate: FrameRate::default(),
            devices,
            session: None,
            stop: MirrorStop::default(),
        }
    }

    pub fn phase(&self) -> &MirrorPhase {
        &self.phase
    }

    pub fn jpeg(&self) -> Option<&[u8]> {
        self.jpeg.as_deref()
    }

    pub fn pixel_size(&self) -> Option<Size> {
        self.pixel_size
    }

    pub fn frames_per_second(&self) -> Option<f64> {
        self.rate.per_second()
    }

    /// What stops a `mirror` under way: the view keeps it, as the model is busy.
    pub fn stopper(&self) -> MirrorStop {
        self.stop.clone()
    }

    /// Applies the frames of `id`'s device, `scale` of its pixels, until the device is gone or
    /// [`MirrorStop::stop`]. Mirroring the same session again keeps its last frame on screen
    /// until a new one arrives; another session starts empty.
    pub async fn mirror(&mut self, id: &SessionId, scale: f64) {
        self.begin(id);
        let stop = Arc::clone(&self.stop.0);
        let stopped = stop.notified();
        tokio::pin!(stopped);
        // Registered before the first await, so a stop while the stream opens isn't missed.
        stopped.as_mut().enable();
        let devices = Arc::clone(&self.devices);
        let mut frames = tokio::select! {
            biased;
            () = &mut stopped => return self.stopped(),
            frames = devices.frames(id, scale) => match frames {
                Ok(frames) => frames,
                Err(error) => return self.failed(error),
            },
        };
        loop {
            tokio::select! {
                biased;
                () = &mut stopped => return self.stopped(),
                frame = frames.next() => match frame {
                    Some(Ok(frame)) => self.show(frame),
                    Some(Err(error)) => return self.failed(error),
                    None => return self.ended(),
                },
            }
        }
    }

    /// The start of a mirror of `id`: an empty one for another session; the last frame,
    /// stopped, for the same.
    pub fn begin(&mut self, id: &SessionId) {
        if self.session.as_ref() != Some(id) {
            self.session = Some(*id);
            self.jpeg = None;
            self.pixel_size = None;
        }
        // The last frame is stale until a new one arrives, so it isn't live yet.
        self.phase = if self.jpeg.is_none() {
            MirrorPhase::Waiting
        } else {
            MirrorPhase::Stopped
        };
        self.rate = FrameRate::default();
    }

    pub fn show(&mut self, frame: DeviceFrame) {
        self.jpeg = Some(frame.jpeg);
        self.pixel_size = Some(frame.size);
        self.rate.record(frame.captured_at);
        self.phase = MirrorPhase::Live;
    }

    pub fn stopped(&mut self) {
        self.phase = MirrorPhase::Stopped;
    }

    pub fn ended(&mut self) {
        self.phase = MirrorPhase::Ended;
    }

    pub fn failed(&mut self, error: CrampetError) {
        self.phase = MirrorPhase::Unavailable(error);
    }
}
