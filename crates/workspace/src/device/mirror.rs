//! `DeviceMirrorModel.swift`.

use std::pin::Pin;
use std::sync::Arc;

use crampet_device::DeviceFrame;
use crampet_primitives::{CrampetError, SessionId, Size};
use tokio::sync::Notify;
use tokio::sync::futures::OwnedNotified;

use super::{DeviceFrames, DeviceStreaming, FrameRate};
use crate::step::Step;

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
    /// The latest `mirror`: an earlier one's frames are dropped.
    mirroring: u64,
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
            mirroring: 0,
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
        self.begin_mirror(id, scale).run(self).await;
    }

    pub fn begin_mirror(&mut self, id: &SessionId, scale: f64) -> Step<Self> {
        self.begin(id);
        self.mirroring += 1;
        let mirroring = self.mirroring;
        let mut stopped = Box::pin(Arc::clone(&self.stop.0).notified_owned());
        // Registered now, so a stop while the stream opens isn't missed.
        stopped.as_mut().enable();
        let (devices, id) = (Arc::clone(&self.devices), *id);
        Step::wait(
            async move {
                let opened = tokio::select! {
                    biased;
                    () = &mut stopped => None,
                    frames = devices.frames(&id, scale) => Some(frames),
                };
                (opened, stopped)
            },
            move |model: &mut Self, (opened, stopped)| {
                if model.mirroring != mirroring {
                    return Step::Done;
                }
                match opened {
                    None => model.stopped(),
                    Some(Err(error)) => model.failed(error),
                    Some(Ok(frames)) => return Self::next_frame(frames, stopped, mirroring),
                }
                Step::Done
            },
        )
    }

    fn next_frame(
        mut frames: DeviceFrames,
        mut stopped: Pin<Box<OwnedNotified>>,
        mirroring: u64,
    ) -> Step<Self> {
        Step::wait(
            async move {
                let frame = tokio::select! {
                    biased;
                    () = &mut stopped => None,
                    frame = frames.next() => Some(frame),
                };
                (frame, frames, stopped)
            },
            move |model: &mut Self, (frame, frames, stopped)| {
                if model.mirroring != mirroring {
                    return Step::Done;
                }
                match frame {
                    None => model.stopped(),
                    Some(None) => model.ended(),
                    Some(Some(Err(error))) => model.failed(error),
                    Some(Some(Ok(frame))) => {
                        model.show(frame);
                        return Self::next_frame(frames, stopped, mirroring);
                    }
                }
                Step::Done
            },
        )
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
