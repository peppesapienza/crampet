//! `Engine::screen_frames`, a running session's device as frames, on a fake platform whose driver
//! hangs on a snapshot, so the run lasts until the test cancels it.

use crate::support;

use std::future::Future;
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, SystemTime};

use async_trait::async_trait;
use crampet_device::{
    ActionOutcome, DeviceFrame, ElementAction, ElementTarget, ScreenFrames, Snapshot,
};
use crampet_device_test_support::{ScreenOnlyDriver, ui_driver};
use crampet_engine::session_event::{LogLevel, SessionEvent};
use crampet_engine::{Engine, EventStream, Recording, RunHandle, RunRequest};

use crampet_persistence::SessionFolder;
use crampet_primitives::error::Code;
use crampet_primitives::{CrampetError, SessionId, Size};
use support::FakePlatform;
use support::runs::{Setup, on_sim_1, only, run_to_end, set_up};

const RECORDING_SCALE: f64 = 0.33;

/// A hung stream fails the test instead of stalling the run.
async fn within_a_minute<T>(test: impl Future<Output = T>) -> T {
    tokio::time::timeout(Duration::from_mins(1), test)
        .await
        .expect("the test took over a minute")
}

/// A run that stays in its first step, its driver showing frames.
async fn start_mirroring(
    gated: bool,
    request: RunRequest,
) -> (Engine, FakePlatform, Arc<MirroringDriver>, RunHandle) {
    let driver = Arc::new(MirroringDriver::default());
    let (engine, platform, project) = set_up(Setup {
        ui: Some(ui_driver(&driver)),
        gated,
        ..Setup::default()
    })
    .await;
    let handle = engine.start_run(&project, request).await.unwrap();
    (engine, platform, driver, handle)
}

/// Waits for the run's step to start, and returns that entry's number.
async fn step_started(events: &mut EventStream) -> u64 {
    loop {
        let entry = events.next().await.unwrap().unwrap();
        if matches!(entry.event, SessionEvent::RunStepStarted { .. }) {
            return entry.seq;
        }
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn frames_follow_the_run_and_end_with_it() {
    within_a_minute(async {
        // Given a running session
        let (engine, _, driver, handle) = start_mirroring(false, only("b.next")).await;

        // When its frames are followed
        let mut frames = engine
            .screen_frames(&handle.session, 50.0, 0.25)
            .unwrap()
            .start();
        for _ in 0..3 {
            frames.next().await.unwrap().unwrap();
        }

        // Then they're captured at the scale asked for, beside the recording's own
        let mirrored = driver.mirrored();
        assert!(mirrored.len() >= 3);
        assert_eq!(mirrored, vec![0.25; mirrored.len()]);

        // Then the stream ends cleanly with the session, its driver refusing connections
        let following = tokio::spawn(async move {
            while let Some(frame) = frames.next().await {
                frame?;
            }
            Ok::<_, CrampetError>(())
        });
        engine.cancel(&handle.session).await;
        driver.stop();
        following.await.unwrap().unwrap();
    })
    .await;
}

#[tokio::test(flavor = "multi_thread")]
async fn nothing_is_captured_until_the_frames_are_iterated() {
    within_a_minute(async {
        // Given frames asked for on a running step, not yet iterated
        let (engine, _, driver, handle) = start_mirroring(false, only("b.next")).await;
        let frames = engine
            .screen_frames(&handle.session, 50.0, ScreenFrames::DEFAULT_SCALE)
            .unwrap();
        step_started(&mut engine.events(&handle.session, 1).await).await;
        tokio::time::sleep(Duration::from_millis(100)).await;
        assert_eq!(driver.mirrored(), Vec::<f64>::new());

        // When they're iterated
        frames.start().next().await.unwrap().unwrap();

        // Then the capture starts
        assert_ne!(driver.mirrored(), Vec::<f64>::new());
        engine.cancel(&handle.session).await;
    })
    .await;
}

#[tokio::test(flavor = "multi_thread")]
async fn frames_wait_for_the_device_to_come_up() {
    within_a_minute(async {
        // Given frames iterated while the build still runs
        let (engine, platform, driver, handle) = start_mirroring(true, only("b.next")).await;
        let frames = engine
            .screen_frames(&handle.session, 50.0, ScreenFrames::DEFAULT_SCALE)
            .unwrap();
        let first = tokio::spawn(async move { frames.start().next().await });
        tokio::time::sleep(Duration::from_millis(100)).await;
        assert_eq!(driver.scales(), Vec::<f64>::new());

        // When the build ends
        platform.builds.release();

        // Then the first frame comes
        assert!(matches!(first.await.unwrap(), Some(Ok(_))));
        engine.cancel(&handle.session).await;
    })
    .await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_cancelled_run_keeps_its_frames() {
    within_a_minute(async {
        // Given a run in its step
        let (engine, _, _, handle) = start_mirroring(false, only("b.next")).await;
        let step = step_started(&mut engine.events(&handle.session, 1).await).await;

        // When it's cancelled
        engine.cancel(&handle.session).await;

        // Then the step's frame is on disk
        let folder = SessionFolder::new(handle.folder.path());
        let frames = folder.frames().unwrap();
        let started = frames.iter().find(|frame| frame.seq == Some(step)).unwrap();
        assert!(folder.artifacts().join(&started.file).is_file());

        // Then replay reads the same track through Engine, its pictures as files
        let track = engine.frame_track(&handle.session).await.unwrap();
        assert_eq!(track.len(), frames.len());
        let read = track.iter().find(|frame| frame.seq == Some(step)).unwrap();
        assert_eq!(read.at, started.at);
        assert!(read.file.is_file());

        // Then the track is the session's replay, not a flow's evidence
        let evidence = engine.evidence(&handle.session).await.unwrap();
        let is_frame = |path: &str| path.starts_with("run~frames/");
        assert!(!evidence.files.iter().any(|file| is_frame(&file.path)));
    })
    .await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_run_that_does_not_record_its_screen_keeps_no_frame_track() {
    within_a_minute(async {
        // Given a run that doesn't record
        let request = RunRequest {
            recording: Recording::Off,
            ..only("b.next")
        };
        let (engine, _, driver, handle) = start_mirroring(false, request).await;
        let mut events = engine.events(&handle.session, 1).await;
        step_started(&mut events).await;
        // Long enough for a recording to have taken a frame, were one running.
        tokio::time::sleep(Duration::from_millis(100)).await;
        assert_eq!(driver.scales(), Vec::<f64>::new());

        // When it's cancelled
        engine.cancel(&handle.session).await;
        let mut rest = Vec::new();
        while let Some(entry) = events.next().await {
            rest.push(entry.unwrap().event);
        }

        // Then there's no track and no warning about one
        let folder = SessionFolder::new(handle.folder.path());
        assert!(!folder.artifacts().join("run~frames").exists());
        let is_warning = |event: &SessionEvent| {
            matches!(
                event,
                SessionEvent::Log {
                    level: LogLevel::Warning,
                    ..
                }
            )
        };
        assert!(!rest.iter().any(is_warning));
        let track = engine.frame_track(&handle.session).await.unwrap();
        assert_eq!(track, Vec::new());
    })
    .await;
}

#[tokio::test]
async fn a_session_that_ended_without_a_device_has_no_frames() {
    // Given a run whose build failed
    let (engine, _, project) = set_up(Setup {
        build_failure: Some(CrampetError::new(Code::BuildFailed, "App didn't build")),
        ..Setup::default()
    })
    .await;
    let (handle, _) = run_to_end(&engine, &project, on_sim_1()).await;

    // When its frames are asked for, live and recorded
    let mut frames = engine
        .screen_frames(
            &handle.session,
            ScreenFrames::DEFAULT_RATE,
            ScreenFrames::DEFAULT_SCALE,
        )
        .unwrap()
        .start();
    let first = frames.next().await;
    let track = engine.frame_track(&handle.session).await.unwrap();

    // Then there are none
    assert!(first.is_none());
    assert_eq!(track, Vec::new());
}

#[test]
fn a_frame_track_naming_a_file_outside_its_artifacts_drops_it() {
    // Given a track whose lines point in and out of the folder
    let folder = support::folder();
    let frames = folder.join("artifacts").join("run~frames");
    std::fs::create_dir_all(&frames).unwrap();
    let lines: Vec<String> = [
        "run~frames/1.jpg",
        "../../outside.jpg",
        "run~frames/../../outside.jpg",
        "/etc/outside.jpg",
        "C:/outside.jpg",
        "run~frames\\..\\..\\outside.jpg",
    ]
    .iter()
    .map(|file| {
        format!(
            "{{\"at\":\"2026-12-13T03:55:08.527Z\",\"file\":{file:?},\"width\":1,\"height\":2}}"
        )
    })
    .collect();
    std::fs::write(frames.join("index.ndjson"), lines.join("\n")).unwrap();

    // When it's read
    let track = Engine::recorded_frame_track(&folder).unwrap();

    // Then only the file inside is kept
    let files: Vec<_> = track.iter().map(|frame| frame.file.clone()).collect();
    assert_eq!(files, [frames.join("1.jpg")]);
}

#[tokio::test]
async fn frames_of_a_session_this_engine_didnt_start_are_refused() {
    // Given an engine with no sessions
    let engine = support::engine(&[]);

    // When / then asking for its frames fails
    let frames = engine.screen_frames(
        &SessionId::new(),
        ScreenFrames::DEFAULT_RATE,
        ScreenFrames::DEFAULT_SCALE,
    );
    assert_eq!(frames.unwrap_err().code, Code::InvalidArguments);
}

#[tokio::test]
async fn frames_refuse_a_rate_or_scale_out_of_range() {
    // Given an ended session
    let (engine, _, project) = set_up(Setup::default()).await;
    let (handle, _) = run_to_end(&engine, &project, only("b.next")).await;

    for (name, rate, scale) in [
        ("no rate", 0.0, 0.5),
        ("no scale", 8.0, 0.0),
        ("a scale over 1", 8.0, 2.0),
    ] {
        // When frames are asked for
        let frames = engine.screen_frames(&handle.session, rate, scale);

        // Then it's refused
        let code = frames.unwrap_err().code;
        assert_eq!(code, Code::InvalidArguments, "{name}");
    }
}

/// A driver that shows frames at once and never shows a screen, so a step waits until the run
/// is cancelled; once `stop`ped, it refuses connections like a driver that has exited.
#[derive(Default)]
struct MirroringDriver {
    state: Mutex<MirroringState>,
}

#[derive(Default)]
struct MirroringState {
    scales: Vec<f64>,
    stopped: bool,
}

impl MirroringDriver {
    /// The scales asked for by someone other than the session's recording.
    fn mirrored(&self) -> Vec<f64> {
        let mut scales = self.scales();
        scales.retain(|scale| *scale != RECORDING_SCALE);
        scales
    }

    fn scales(&self) -> Vec<f64> {
        self.state
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .scales
            .clone()
    }

    fn stop(&self) {
        self.state
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .stopped = true;
    }
}

#[async_trait]
impl ScreenOnlyDriver for MirroringDriver {
    async fn snapshot(&self, _: &str, _: u64, _: bool) -> Result<Snapshot, CrampetError> {
        tokio::time::sleep(Duration::from_hours(1)).await;
        Err(CrampetError::new(Code::Internal, "cancelled"))
    }

    async fn act(
        &self,
        _: &ElementAction,
        _: &ElementTarget,
        _: &str,
        _: Duration,
    ) -> Result<ActionOutcome, CrampetError> {
        Err(CrampetError::new(Code::Internal, "cancelled"))
    }

    async fn hide_keyboard(&self, _: &str) -> Result<(), CrampetError> {
        Ok(())
    }

    async fn screen_frame(&self, scale: f64) -> Result<DeviceFrame, CrampetError> {
        let stopped = {
            let mut state = self.state.lock().unwrap_or_else(PoisonError::into_inner);
            state.scales.push(scale);
            state.stopped
        };
        if stopped {
            return Err(CrampetError::new(
                Code::DriverUnavailable,
                "Can't reach the driver",
            ));
        }
        tokio::time::sleep(Duration::from_millis(2)).await;
        Ok(DeviceFrame {
            jpeg: vec![0xFF, 0xD8],
            size: Size {
                width: 98.0,
                height: 213.0,
            },
            captured_at: SystemTime::now(),
        })
    }
}
