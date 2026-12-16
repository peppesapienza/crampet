//! The services over a real `Engine` with fake platform adapters (Engine's own test support),
//! driven from an executor that isn't tokio, as GPUI's isn't.

#![allow(dead_code, reason = "each test binary uses some of the support")]

use std::future::Future;
use std::pin::pin;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, PoisonError};
use std::task::{Context, Poll, Wake, Waker};
use std::thread::{self, Thread};
use std::time::{Duration, Instant, SystemTime};

use async_trait::async_trait;
use crampet_app::EngineServices;
use crampet_app::bridge::Bridge;
use crampet_device::{
    ActionOutcome, DeviceFrame, ElementAction, ElementTarget, Snapshot, UiDriver,
};
use crampet_device_test_support::ScreenOnlyDriver;
use crampet_engine::Engine;
use crampet_engine::session_event::{SessionEntry, SessionEvent, SessionState};

use crampet_primitives::error::Code;
use crampet_primitives::{CrampetError, Size};
use crampet_projects::Project;
use tokio::runtime::Runtime;

use crate::engine_support::FakePlatform;
use crate::engine_support::runs::{Setup, set_up};

const PATIENCE: Duration = Duration::from_mins(1);

/// Polls `future` on this thread with no tokio runtime around it: a port that needed one would
/// panic here, as it would in the app.
pub fn block_on<T>(future: impl Future<Output = T>) -> T {
    struct Unpark(Thread);
    impl Wake for Unpark {
        fn wake(self: Arc<Self>) {
            self.0.unpark();
        }
    }
    let waker = Waker::from(Arc::new(Unpark(thread::current())));
    let mut context = Context::from_waker(&waker);
    let mut future = pin!(future);
    let deadline = Instant::now() + PATIENCE;
    loop {
        if let Poll::Ready(value) = future.as_mut().poll(&mut context) {
            return value;
        }
        assert!(Instant::now() < deadline, "the future never finished");
        thread::park_timeout(Duration::from_millis(100));
    }
}

/// Waits for what another thread does.
#[track_caller]
pub fn eventually(what: &str, mut holds: impl FnMut() -> bool) {
    let deadline = Instant::now() + PATIENCE;
    while !holds() {
        assert!(Instant::now() < deadline, "never: {what}");
        thread::sleep(Duration::from_millis(5));
    }
}

pub fn runtime() -> Runtime {
    tokio::runtime::Builder::new_multi_thread()
        .worker_threads(2)
        .enable_all()
        .build()
        .unwrap()
}

pub fn services(runtime: &Runtime, engine: &Engine) -> Arc<EngineServices> {
    Arc::new(EngineServices::new(
        engine.clone(),
        Bridge::new(runtime.handle().clone()),
    ))
}

/// A project on a fake platform, and the services over its engine.
pub struct Harness {
    pub services: Arc<EngineServices>,
    pub engine: Engine,
    pub platform: FakePlatform,
    pub project: Project,
    pub runtime: Runtime,
}

impl Harness {
    pub fn new(setup: Setup) -> Self {
        let runtime = runtime();
        let (engine, platform, project) = runtime.block_on(set_up(setup));
        Self {
            services: services(&runtime, &engine),
            engine,
            platform,
            project,
            runtime,
        }
    }

    /// The runtime's tasks that haven't finished.
    pub fn tasks(&self) -> usize {
        self.runtime.metrics().num_alive_tasks()
    }
}

/// How the session ended, from the last state its entries record.
pub fn final_state(entries: &[SessionEntry]) -> Option<SessionState> {
    entries.iter().rev().find_map(|entry| match &entry.event {
        SessionEvent::StateChanged { state, .. } => Some(*state),
        _ => None,
    })
}

/// A device that only has a screen: its steps wait until cancelled, and it counts the frames it
/// was asked for.
#[derive(Default)]
pub struct MirroredDevice {
    stopped: AtomicBool,
    captures: AtomicUsize,
    scales: Mutex<Vec<f64>>,
}

impl MirroredDevice {
    pub fn driver(self: &Arc<Self>) -> Arc<dyn UiDriver> {
        crampet_device_test_support::ui_driver(self)
    }

    /// Refuses frames from now on, as a driver that has stopped does.
    pub fn stop(&self) {
        self.stopped.store(true, Ordering::SeqCst);
    }

    pub fn captures(&self) -> usize {
        self.captures.load(Ordering::SeqCst)
    }

    pub fn scales(&self) -> Vec<f64> {
        self.scales
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clone()
    }
}

#[async_trait]
impl ScreenOnlyDriver for MirroredDevice {
    async fn snapshot(&self, _: &str, _: u64, _: bool) -> Result<Snapshot, CrampetError> {
        std::future::pending().await
    }

    async fn act(
        &self,
        _: &ElementAction,
        _: &ElementTarget,
        _: &str,
        _: Duration,
    ) -> Result<ActionOutcome, CrampetError> {
        Err(CrampetError::new(Code::Internal, "not scripted"))
    }

    async fn screen_frame(&self, scale: f64) -> Result<DeviceFrame, CrampetError> {
        self.captures.fetch_add(1, Ordering::SeqCst);
        self.scales
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .push(scale);
        if self.stopped.load(Ordering::SeqCst) {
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
