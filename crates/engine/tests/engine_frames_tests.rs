//! `EngineFramesTests.swift`: `Engine::screen_frames`, a running session's device as frames, on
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
use crampet_engine::{RunRequest, SessionEvent};
use crampet_primitives::error::Code;
use crampet_primitives::{CrampetError, FlowId, SessionId, Size};
use support::collect;
use support::runs::{Setup, on_sim_1, set_up};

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
        let scales = driver.scales();
        assert_eq!(scales, vec![0.25; scales.len()]);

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
        assert_eq!(driver.scales(), Vec::<f64>::new());

        frames.start().next().await.unwrap().unwrap();
        assert_ne!(driver.scales(), Vec::<f64>::new());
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
