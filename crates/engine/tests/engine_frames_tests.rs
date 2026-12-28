//! `Engine::screen_frames`, a running session's device as frames, on
//! a fake platform whose driver hangs on a snapshot, so the run lasts until the test cancels it.

mod support;

use std::future::Future;
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, SystemTime};

use async_trait::async_trait;
use crampet_device::{
    ActionOutcome, DeviceFrame, ElementAction, ElementTarget, ScreenFrames, Snapshot,
};
use crampet_device_test_support::{ScreenOnlyDriver, ui_driver};
use crampet_engine::session_event::{LogLevel, SessionEvent};
use crampet_engine::{Engine, Recording, RunRequest};

use crampet_persistence::SessionFolder;
use crampet_primitives::error::Code;
use crampet_primitives::{CrampetError, FlowId, SessionId, Size};
use support::collect;
use support::runs::{Setup, on_sim_1, set_up};

const RECORDING_SCALE: f64 = 0.33;

fn request() -> RunRequest {
    RunRequest {
        flows: vec![FlowId::new("b.next")],
        ..on_sim_1()
    }
}

/// Swift's `.timeLimit(.minutes(1))`.
async fn within_a_minute<T>(test: impl Future<Output = T>) -> T {
    tokio::time::timeout(Duration::from_mins(1), test)
        .await
        .expect("the test took over a minute")
}

#[tokio::test(flavor = "multi_thread")]
async fn frames_follow_the_run_and_end_with_it() {
    within_a_minute(async {
        let driver = Arc::new(MirroringDriver::default());
        let (engine, _, project) = set_up(Setup {
            ui: Some(ui_driver(&driver)),
            ..Setup::default()
        })
        .await;
        let handle = engine.start_run(&project, request()).await.unwrap();

        let mut frames = engine
            .screen_frames(&handle.session, 50.0, 0.25)
            .unwrap()
            .start();
        for _ in 0..3 {
            frames.next().await.unwrap().unwrap();
        }
        // The session's recording captures at its own scale until the mirror's frames feed it.
        let mirrored = driver.mirrored();
        assert!(mirrored.len() >= 3);
        assert_eq!(mirrored, vec![0.25; mirrored.len()]);

        // The session ends: its driver stops, which the fake shows by refusing connections.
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
        let driver = Arc::new(MirroringDriver::default());
        let (engine, _, project) = set_up(Setup {
            ui: Some(ui_driver(&driver)),
            ..Setup::default()
        })
        .await;
        let handle = engine.start_run(&project, request()).await.unwrap();

        let frames = engine
            .screen_frames(&handle.session, 50.0, ScreenFrames::DEFAULT_SCALE)
            .unwrap();
        let mut events = engine.events(&handle.session, 1).await;
        while let Some(entry) = events.next().await {
            if matches!(entry.unwrap().event, SessionEvent::RunStepStarted { .. }) {
                break;
            }
        }
        tokio::time::sleep(Duration::from_millis(100)).await;
        assert_eq!(driver.mirrored(), Vec::<f64>::new());

        frames.start().next().await.unwrap().unwrap();
        assert_ne!(driver.mirrored(), Vec::<f64>::new());
        engine.cancel(&handle.session).await;
    })
    .await;
}

#[tokio::test(flavor = "multi_thread")]
async fn frames_wait_for_the_device_to_come_up() {
    within_a_minute(async {
        let driver = Arc::new(MirroringDriver::default());
        let (engine, platform, project) = set_up(Setup {
            ui: Some(ui_driver(&driver)),
            gated: true,
            ..Setup::default()
        })
        .await;
        let handle = engine.start_run(&project, request()).await.unwrap();

        let frames = engine
            .screen_frames(&handle.session, 50.0, ScreenFrames::DEFAULT_SCALE)
            .unwrap();
        let first = tokio::spawn(async move { frames.start().next().await });
        tokio::time::sleep(Duration::from_millis(300)).await;
        assert_eq!(
            driver.scales(),
            Vec::<f64>::new(),
            "the build hasn't finished"
        );
        platform.builds.release();

        assert!(matches!(first.await.unwrap(), Some(Ok(_))));
        engine.cancel(&handle.session).await;
    })
    .await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_cancelled_run_keeps_its_frames() {
    within_a_minute(async {
        let driver = Arc::new(MirroringDriver::default());
        let (engine, _, project) = set_up(Setup {
            ui: Some(ui_driver(&driver)),
            ..Setup::default()
        })
        .await;
        let handle = engine.start_run(&project, request()).await.unwrap();
        let mut events = engine.events(&handle.session, 1).await;
        let step = loop {
            let entry = events.next().await.unwrap().unwrap();
            if matches!(entry.event, SessionEvent::RunStepStarted { .. }) {
                break entry.seq;
            }
        };

        engine.cancel(&handle.session).await;

        let folder = SessionFolder::new(handle.folder.path());
        let frames = folder.frames().unwrap();
        let started = frames.iter().find(|frame| frame.seq == Some(step)).unwrap();
        assert!(folder.artifacts().join(&started.file).is_file());
        // Replay reads the same track through Engine, its pictures as files.
        let track = engine.frame_track(&handle.session).await.unwrap();
        assert_eq!(track.len(), frames.len());
        let read = track.iter().find(|frame| frame.seq == Some(step)).unwrap();
        assert_eq!(read.at, started.at);
        assert!(read.file.is_file());
        // The track is the session's replay, not a flow's evidence.
        let evidence = engine.evidence(&handle.session).await.unwrap();
        assert!(
            evidence
                .files
                .iter()
                .all(|file| !file.path.starts_with("run~frames/"))
        );
    })
    .await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_run_that_does_not_record_its_screen_keeps_no_frame_track() {
    within_a_minute(async {
        let driver = Arc::new(MirroringDriver::default());
        let (engine, _, project) = set_up(Setup {
            ui: Some(ui_driver(&driver)),
            ..Setup::default()
        })
        .await;
        let handle = engine
            .start_run(
                &project,
                RunRequest {
                    recording: Recording::Off,
                    ..request()
                },
            )
            .await
            .unwrap();
        let mut events = engine.events(&handle.session, 1).await;
        while let Some(entry) = events.next().await {
            if matches!(entry.unwrap().event, SessionEvent::RunStepStarted { .. }) {
                break;
            }
        }
        // Long enough for a recording to have taken a frame, were one running.
        tokio::time::sleep(Duration::from_millis(100)).await;
        assert_eq!(driver.scales(), Vec::<f64>::new());

        engine.cancel(&handle.session).await;
        let entries = collect(engine.events(&handle.session, 1).await).await;

        assert!(
            !SessionFolder::new(handle.folder.path())
                .artifacts()
                .join("run~frames")
                .exists()
        );
        assert!(!entries.iter().any(|entry| matches!(
            entry.event,
            SessionEvent::Log {
                level: LogLevel::Warning,
                ..
            }
        )));
        assert_eq!(
            engine.frame_track(&handle.session).await.unwrap(),
            Vec::new()
        );
    })
    .await;
}

#[tokio::test]
async fn a_session_that_ended_without_a_device_has_no_frames() {
    let failure = CrampetError::new(Code::BuildFailed, "App didn't build");
    let (engine, _, project) = set_up(Setup {
        build_failure: Some(failure),
        ..Setup::default()
    })
    .await;
    let handle = engine.start_run(&project, on_sim_1()).await.unwrap();
    collect(engine.events(&handle.session, 1).await).await;

    let mut frames = engine
        .screen_frames(
            &handle.session,
            ScreenFrames::DEFAULT_RATE,
            ScreenFrames::DEFAULT_SCALE,
        )
        .unwrap()
        .start();
    let mut count = 0;
    while let Some(frame) = frames.next().await {
        frame.unwrap();
        count += 1;
    }

    assert_eq!(count, 0);
    assert_eq!(
        engine.frame_track(&handle.session).await.unwrap(),
        Vec::new()
    );
}

#[tokio::test]
async fn the_frame_track_of_an_unknown_session_is_refused() {
    let engine = support::engine(&[]);

    let error = engine.frame_track(&SessionId::new()).await.unwrap_err();

    assert_eq!(error.code, Code::InvalidArguments);
}

#[test]
fn a_frame_track_naming_a_file_outside_its_artifacts_drops_it() {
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

    let track = Engine::recorded_frame_track(&folder).unwrap();

    let files: Vec<_> = track.iter().map(|frame| frame.file.clone()).collect();
    assert_eq!(
        files,
        [folder.join("artifacts").join("run~frames").join("1.jpg")]
    );
}

#[tokio::test]
async fn a_session_this_engine_didnt_start_has_no_frames() {
    let engine = support::engine(&[]);

    let error = engine
        .screen_frames(
            &SessionId::new(),
            ScreenFrames::DEFAULT_RATE,
            ScreenFrames::DEFAULT_SCALE,
        )
        .unwrap_err();

    assert_eq!(error.code, Code::InvalidArguments);
}

#[tokio::test]
async fn frames_refuse_a_rate_or_scale_out_of_range() {
    for (rate, scale) in [(0.0, 0.5), (8.0, 0.0), (8.0, 2.0)] {
        let (engine, _, project) = set_up(Setup::default()).await;
        let handle = engine.start_run(&project, request()).await.unwrap();
        collect(engine.events(&handle.session, 1).await).await;

        let error = engine
            .screen_frames(&handle.session, rate, scale)
            .unwrap_err();

        assert_eq!(error.code, Code::InvalidArguments, "{rate}, {scale}");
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
