//! `DeviceMirrorModelTests.swift`: the live mirror on canned frames, or frames a test sends.
//!
//! Swift reads the model from the test while `mirror` runs in a `Task`; here `mirror` borrows
//! the model, so a test runs it beside a driver in `tokio::join!` and looks once it stops, or
//! steps through `begin`, as `mirror` does, to look between.

use std::sync::{Arc, Mutex};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use async_trait::async_trait;
use crampet_device::DeviceFrame;
use crampet_primitives::error::Code;
use crampet_primitives::{CrampetError, SessionId, Size};
use crampet_workspace::device::{
    DeviceFrames, DeviceMirrorModel, DeviceStreaming, FrameReplay, FrameSender, MirrorPhase,
};

#[derive(Debug, Clone)]
enum Script {
    Canned(Vec<DeviceFrame>, Option<CrampetError>),
    Failing(CrampetError),
    /// Frames arrive as the test sends them, and never end.
    Open,
}

/// Serves canned frames, or whatever a test sends.
#[derive(Debug)]
struct FakeDevices {
    script: Script,
    /// Of the latest `Open` stream.
    sender: Mutex<Option<FrameSender>>,
    requests: Mutex<Vec<(SessionId, f64)>>,
}

impl FakeDevices {
    fn new(script: Script) -> Arc<Self> {
        Arc::new(Self {
            script,
            sender: Mutex::default(),
            requests: Mutex::default(),
        })
    }

    fn send(&self, frame: DeviceFrame) {
        let sender = self.sender.lock().unwrap();
        sender.as_ref().expect("a stream").send(Ok(frame)).unwrap();
    }

    fn scales(&self) -> Vec<f64> {
        self.requests.lock().unwrap().iter().map(|r| r.1).collect()
    }
}

#[async_trait]
impl DeviceStreaming for FakeDevices {
    async fn frames(&self, session: &SessionId, scale: f64) -> Result<DeviceFrames, CrampetError> {
        self.requests.lock().unwrap().push((*session, scale));
        let (sender, frames) = DeviceFrames::channel();
        match &self.script {
            Script::Failing(error) => return Err(error.clone()),
            Script::Open => *self.sender.lock().unwrap() = Some(sender),
            Script::Canned(canned, error) => {
                for frame in canned {
                    sender.send(Ok(frame.clone())).unwrap();
                }
                if let Some(error) = error {
                    sender.send(Err(error.clone())).unwrap();
                }
            }
        }
        Ok(frames)
    }
}

fn sample_at(number: u32, captured_at: SystemTime) -> DeviceFrame {
    DeviceFrame {
        jpeg: format!("frame {number}").into_bytes(),
        size: Size {
            width: 397.0,
            height: 865.0,
        },
        captured_at,
    }
}

fn sample(number: u32) -> DeviceFrame {
    sample_at(number, SystemTime::now())
}

/// Sends `frame` on the open stream once `mirror` asks for it, lets `mirror` show it, then stops
/// it.
async fn send_then_stop(devices: &FakeDevices, model_stop: impl FnOnce(), frame: DeviceFrame) {
    while devices.sender.lock().unwrap().is_none() {
        tokio::task::yield_now().await;
    }
    devices.send(frame);
    // On the current-thread runtime, a few turns of `join!` let `mirror` read the frame before
    // the stop, which it checks first.
    for _ in 0..4 {
        tokio::task::yield_now().await;
    }
    model_stop();
}

#[test]
fn waits_for_the_first_frame() {
    let model = DeviceMirrorModel::new(FakeDevices::new(Script::Canned(Vec::new(), None)));
    assert_eq!(model.phase(), &MirrorPhase::Waiting);
    assert_eq!(model.jpeg(), None);
}

#[tokio::test]
async fn shows_the_newest_frame_and_ends_with_the_device() {
    let mut model = DeviceMirrorModel::new(FakeDevices::new(Script::Canned(
        vec![sample(1), sample(2)],
        None,
    )));
    model.mirror(&SessionId::new(), 0.33).await;
    assert_eq!(model.jpeg(), Some(sample(2).jpeg.as_slice()));
    assert_eq!(
        model.pixel_size(),
        Some(Size {
            width: 397.0,
            height: 865.0
        })
    );
    assert_eq!(model.phase(), &MirrorPhase::Ended);
}

#[tokio::test]
async fn is_live_from_the_first_frame_on() {
    let devices = FakeDevices::new(Script::Open);
    let mut model = DeviceMirrorModel::new(devices.clone());
    let stop = model.stopper();

    // Live once a frame arrives: the stepwise API `mirror` applies it through.
    let mut stepped = DeviceMirrorModel::new(devices.clone());
    let session = SessionId::new();
    stepped.begin(&session);
    stepped.show(sample(1));
    assert_eq!(stepped.phase(), &MirrorPhase::Live);

    tokio::join!(
        model.mirror(&session, 0.33),
        send_then_stop(&devices, || stop.stop(), sample(1)),
    );
    assert_eq!(model.phase(), &MirrorPhase::Stopped);
    assert_eq!(model.jpeg(), Some(sample(1).jpeg.as_slice()));
}

#[tokio::test]
async fn asks_for_the_scale_it_shows() {
    let devices = FakeDevices::new(Script::Canned(Vec::new(), None));
    let mut model = DeviceMirrorModel::new(devices.clone());
    model.mirror(&SessionId::new(), 0.5).await;
    assert_eq!(devices.scales(), [0.5]);
}

#[tokio::test]
async fn measures_the_frame_rate() {
    let start = UNIX_EPOCH + Duration::from_secs(1_000);
    let devices = FakeDevices::new(Script::Open);
    let mut model = DeviceMirrorModel::new(devices.clone());
    let stop = model.stopper();
    // One at a time: frames sent faster than they're read replace each other.
    let send = async {
        while devices.sender.lock().unwrap().is_none() {
            tokio::task::yield_now().await;
        }
        for n in 0..5 {
            devices.send(sample_at(
                n,
                start + Duration::from_secs_f64(f64::from(n) * 0.125),
            ));
            for _ in 0..4 {
                tokio::task::yield_now().await;
            }
        }
        stop.stop();
    };
    let session = SessionId::new();
    tokio::join!(model.mirror(&session, 0.33), send);
    assert_eq!(model.frames_per_second(), Some(8.0));
}

#[tokio::test]
async fn a_reader_that_falls_behind_gets_only_the_newest_frame() {
    let (sender, mut frames) = DeviceFrames::channel();
    let [first, second, third, fourth] = [sample(1), sample(2), sample(3), sample(4)];
    for frame in [first, second, third.clone()] {
        sender.send(Ok(frame)).unwrap();
    }
    assert_eq!(frames.next().await, Some(Ok(third)));

    // The last frame is still read once its sender is gone.
    sender.send(Ok(fourth.clone())).unwrap();
    drop(sender);
    assert_eq!(frames.next().await, Some(Ok(fourth)));
    assert_eq!(frames.next().await, None);
}

#[tokio::test]
async fn a_sender_learns_that_the_reader_left() {
    let (sender, frames) = DeviceFrames::channel();
    drop(frames);
    sender.closed().await;
    assert!(sender.send(Ok(sample(1))).is_err());
}

#[tokio::test]
async fn keeps_why_there_are_no_frames() {
    let error = CrampetError::new(Code::InvalidArguments, "not started here");
    let mut model = DeviceMirrorModel::new(FakeDevices::new(Script::Failing(error.clone())));
    model.mirror(&SessionId::new(), 0.33).await;
    assert_eq!(model.phase(), &MirrorPhase::Unavailable(error));
    assert_eq!(model.jpeg(), None);
}

#[tokio::test]
async fn a_stream_that_fails_later_keeps_the_last_frame() {
    let error = CrampetError::new(Code::DriverUnavailable, "gone");
    let mut model = DeviceMirrorModel::new(FakeDevices::new(Script::Canned(
        vec![sample(1)],
        Some(error.clone()),
    )));
    model.mirror(&SessionId::new(), 0.33).await;
    assert_eq!(model.phase(), &MirrorPhase::Unavailable(error));
    assert_eq!(model.jpeg(), Some(sample(1).jpeg.as_slice()));
}

#[tokio::test]
async fn mirroring_the_same_session_again_keeps_its_frame() {
    let devices = FakeDevices::new(Script::Open);
    let mut model = DeviceMirrorModel::new(devices.clone());
    let stop = model.stopper();
    let session = SessionId::new();
    tokio::join!(
        model.mirror(&session, 0.33),
        send_then_stop(&devices, || stop.stop(), sample(1)),
    );

    // What `mirror` starts with: the old frame stays, but it isn't live until a new one arrives.
    model.begin(&session);
    assert_eq!(model.jpeg(), Some(sample(1).jpeg.as_slice()));
    assert_eq!(model.phase(), &MirrorPhase::Stopped);

    *devices.sender.lock().unwrap() = None;
    tokio::join!(
        model.mirror(&session, 0.5),
        send_then_stop(&devices, || stop.stop(), sample(2)),
    );
    assert_eq!(model.jpeg(), Some(sample(2).jpeg.as_slice()));
    assert_eq!(devices.scales(), [0.33, 0.5]);
}

#[tokio::test]
async fn another_session_starts_empty() {
    let devices = FakeDevices::new(Script::Open);
    let mut model = DeviceMirrorModel::new(devices.clone());
    let stop = model.stopper();
    let first = SessionId::new();
    tokio::join!(
        model.mirror(&first, 0.33),
        send_then_stop(&devices, || stop.stop(), sample(1)),
    );

    model.begin(&SessionId::new());

    assert_eq!(model.phase(), &MirrorPhase::Waiting);
    assert_eq!(model.jpeg(), None);
    assert_eq!(model.frames_per_second(), None);
}

#[tokio::test]
async fn replays_recorded_frames_in_order() {
    let mut model = DeviceMirrorModel::new(Arc::new(FrameReplay::fixture(
        "fixture-flows",
        1_000.0,
        false,
    )));
    model.mirror(&SessionId::new(), 0.33).await;
    assert_eq!(model.phase(), &MirrorPhase::Ended);
    assert!(model.jpeg().is_some());
    assert_eq!(model.pixel_size().map(|s| s.width), Some(398.0));
}
