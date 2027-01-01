//! `ScreenFrames` against a driver whose captures take as long as a test says and fail when it
//! says.

use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, UNIX_EPOCH};

use async_trait::async_trait;
use crampet_device::{
    ActionOutcome, DeviceFrame, ElementAction, ElementTarget, ScreenFrames, Snapshot, UiDriver,
};
use crampet_device_test_support::{ScreenOnlyDriver, take, ui_driver};
use crampet_primitives::error::Code;
use crampet_primitives::{CrampetError, Size};
use tokio::time::{Instant, sleep};

type Failure = Box<dyn Fn(usize) -> Option<CrampetError> + Send + Sync>;
type Delay = Box<dyn Fn(usize) -> Duration + Send + Sync>;

/// Frame `n` (counting requests from 0) is captured `n` seconds after 1000, and holds `n` in
/// its last byte.
struct FrameDriver {
    state: Mutex<FrameState>,
    delay: Delay,
    failure: Failure,
}

#[derive(Default)]
struct FrameState {
    starts: Vec<Instant>,
    scales: Vec<f64>,
    in_flight: usize,
    max_in_flight: usize,
}

impl FrameDriver {
    /// Every capture takes `capture`.
    fn new(capture: Duration) -> Arc<Self> {
        Self::failing(capture, |_| None)
    }

    fn failing(
        capture: Duration,
        failure: impl Fn(usize) -> Option<CrampetError> + Send + Sync + 'static,
    ) -> Arc<Self> {
        Self::delayed(failure, move |_| capture)
    }

    /// Capture `n` takes `delay(n)`; `failure` fails requests.
    fn delayed(
        failure: impl Fn(usize) -> Option<CrampetError> + Send + Sync + 'static,
        delay: impl Fn(usize) -> Duration + Send + Sync + 'static,
    ) -> Arc<Self> {
        Arc::new(Self {
            state: Mutex::new(FrameState::default()),
            delay: Box::new(delay),
            failure: Box::new(failure),
        })
    }

    fn starts(&self) -> Vec<Instant> {
        self.state.lock().unwrap().starts.clone()
    }

    fn scales(&self) -> Vec<f64> {
        self.state.lock().unwrap().scales.clone()
    }

    fn in_flight(&self) -> usize {
        self.state.lock().unwrap().in_flight
    }

    fn max_in_flight(&self) -> usize {
        self.state.lock().unwrap().max_in_flight
    }
}

/// Counts a capture in flight until it returns or is dropped.
struct InFlight<'a>(&'a Mutex<FrameState>);

impl Drop for InFlight<'_> {
    fn drop(&mut self) {
        self.0.lock().unwrap().in_flight -= 1;
    }
}

#[async_trait]
impl ScreenOnlyDriver for FrameDriver {
    async fn snapshot(
        &self,
        _app_id: &str,
        _generation: u64,
        _including_system_surfaces: bool,
    ) -> Result<Snapshot, CrampetError> {
        Err(CrampetError::new(Code::Unsupported, "Frames only"))
    }

    async fn act(
        &self,
        _action: &ElementAction,
        _target: &ElementTarget,
        _app_id: &str,
        _timeout: Duration,
    ) -> Result<ActionOutcome, CrampetError> {
        Err(CrampetError::new(Code::Unsupported, "Frames only"))
    }

    async fn screen_frame(&self, scale: f64) -> Result<DeviceFrame, CrampetError> {
        let call = {
            let mut state = self.state.lock().unwrap();
            state.starts.push(Instant::now());
            state.scales.push(scale);
            state.in_flight += 1;
            state.max_in_flight = state.max_in_flight.max(state.in_flight);
            state.starts.len() - 1
        };
        let _in_flight = InFlight(&self.state);
        sleep((self.delay)(call)).await;
        if let Some(failure) = (self.failure)(call) {
            return Err(failure);
        }
        #[expect(clippy::cast_possible_truncation, reason = "a handful of frames")]
        let last = call as u8;
        Ok(DeviceFrame {
            jpeg: vec![0xFF, 0xD8, last],
            size: Size::new(195.0, 422.0),
            captured_at: UNIX_EPOCH + Duration::from_secs(1000 + call as u64),
        })
    }
}

// Everything runs on tokio's paused clock, which moves only once every task is idle. On the wall
// clock, under load, the consumer can read a frame after the next one replaced it (the stream
// keeps the newest only), or two 2 ms captures can finish out of order (#292).
fn frames_of(driver: &Arc<FrameDriver>, rate: f64) -> ScreenFrames {
    ScreenFrames::of(ui_driver(driver), rate, ScreenFrames::DEFAULT_SCALE).unwrap()
}

fn last_bytes(frames: &[DeviceFrame]) -> Vec<u8> {
    frames
        .iter()
        .map(|frame| *frame.jpeg.last().unwrap())
        .collect()
}

#[tokio::test(start_paused = true)]
async fn at_most_one_request_starts_a_period_at_the_scale_asked() {
    // Given frames at 20 a second, scaled to a quarter
    let driver = FrameDriver::new(Duration::from_millis(5));
    let frames = ScreenFrames::of(ui_driver(&driver), 20.0, 0.25).unwrap();
    let begin = Instant::now();

    // When taking ten
    let taken = take(frames.start(), 10).await.unwrap();

    assert_eq!(taken.len(), 10);
    assert_eq!(driver.scales().first(), Some(&0.25));

    // Then the nth request didn't start before n periods
    let mut starts = driver.starts();
    starts.sort();
    assert!(starts.len() >= 10);
    for (n, start) in starts.iter().take(10).enumerate() {
        assert!(*start - begin >= Duration::from_millis(50) * u32::try_from(n).unwrap());
    }
}

#[tokio::test(start_paused = true)]
async fn two_requests_are_in_flight_at_most() {
    // Given a capture that takes three periods
    // A capture takes three periods: a third request must wait for one of the two.
    let driver = FrameDriver::new(Duration::from_millis(150));
    let frames = frames_of(&driver, 20.0);

    // When taking six
    take(frames.start(), 6).await.unwrap();

    // Then a third request waited for one of the two
    assert_eq!(driver.max_in_flight(), 2);
}

#[tokio::test(start_paused = true)]
async fn a_failed_frame_is_skipped() {
    // Given two failures in a row, then one unreachable request
    let driver = FrameDriver::failing(Duration::from_millis(2), |call| match call {
        1 => Some(CrampetError::new(Code::Timeout, "The driver didn't answer")),
        2 => Some(CrampetError::new(Code::XctestException, "No screenshot")),
        4 => Some(CrampetError::new(
            Code::DriverUnavailable,
            "Can't reach the driver",
        )),
        _ => None,
    });

    // When taking frames
    let taken = take(frames_of(&driver, 50.0).start(), 4).await.unwrap();

    // Then the stream goes on past them
    assert_eq!(last_bytes(&taken), [0, 3, 5, 6]);
}

#[tokio::test(start_paused = true)]
async fn a_frame_captured_before_one_already_seen_is_dropped() {
    // Given a slow first capture, so the second arrives first
    let driver = FrameDriver::delayed(
        |_| None,
        |call| Duration::from_millis(if call == 0 { 80 } else { 2 }),
    );
    let frames = frames_of(&driver, 50.0);

    // When taking four
    let taken = take(frames.start(), 4).await.unwrap();

    // Then the first is dropped
    assert_eq!(last_bytes(&taken), [1, 2, 3, 4]);
}

#[tokio::test(start_paused = true)]
async fn polling_stops_when_the_frames_are_dropped() {
    // Given a polling stream
    let driver = FrameDriver::new(Duration::from_millis(5));
    let frames = frames_of(&driver, 100.0);

    // When the consumer takes three and drops it
    take(frames.start(), 3).await.unwrap();

    // Then no request starts or stays
    expect_polling_stopped(&driver).await;
}

#[tokio::test(start_paused = true)]
async fn polling_stops_when_the_consuming_task_is_cancelled() {
    // Given a task consuming frames
    let driver = FrameDriver::new(Duration::from_millis(5));
    let frames = frames_of(&driver, 100.0);
    let received = Arc::new(AtomicUsize::new(0));

    let consumer = tokio::spawn({
        let received = received.clone();
        async move {
            let mut frames = frames.start();
            while let Some(frame) = frames.next().await {
                frame.unwrap();
                received.fetch_add(1, Ordering::SeqCst);
            }
        }
    });
    while received.load(Ordering::SeqCst) < 2 {
        sleep(Duration::from_millis(5)).await;
    }

    // When it is aborted, which drops its `Frames`
    consumer.abort();
    assert!(consumer.await.unwrap_err().is_cancelled());

    // Then no request starts or stays
    expect_polling_stopped(&driver).await;
}

#[tokio::test(start_paused = true)]
async fn the_stream_ends_with_the_error_when_the_driver_is_gone() {
    // Given frames, then a driver that stops answering
    let gone = CrampetError::new(Code::DriverUnavailable, "Can't reach the driver");
    let driver = FrameDriver::failing(Duration::from_millis(2), {
        let gone = gone.clone();
        move |call| (call >= 3).then(|| gone.clone())
    });
    let mut frames = frames_of(&driver, 50.0).start();

    // When reading to the end
    let mut received = Vec::new();
    let error = loop {
        match frames.next().await {
            Some(Ok(frame)) => received.push(frame),
            Some(Err(error)) => break error,
            None => panic!("the stream ended without an error"),
        }
    };

    // Then the error comes after the frames
    assert_eq!(received.len(), 3);
    assert_eq!(error, gone);
}

#[tokio::test(start_paused = true)]
async fn the_stream_goes_on_with_the_driver_that_replaces_a_gone_one() {
    // Given a gone driver, offered once more before its replacement
    let gone = FrameDriver::failing(Duration::from_millis(2), |_| {
        Some(CrampetError::new(Code::DriverUnavailable, "Gone"))
    });
    let next = FrameDriver::new(Duration::from_millis(2));
    let asked = Arc::new(AtomicUsize::new(0));
    let drivers = (ui_driver(&gone), ui_driver(&next));
    let frames = ScreenFrames::new(50.0, ScreenFrames::DEFAULT_SCALE, move || {
        let driver = if asked.fetch_add(1, Ordering::SeqCst) < 2 {
            drivers.0.clone()
        } else {
            drivers.1.clone()
        };
        async move { Ok(Some(driver)) }
    })
    .unwrap()
    .awaiting_replacement(Duration::from_secs(1));

    // When / Then frames come from the new one
    assert_eq!(take(frames.start(), 2).await.unwrap().len(), 2);
}

#[tokio::test(start_paused = true)]
async fn the_stream_ends_at_once_when_there_is_no_device() {
    // Given no driver
    let frames = ScreenFrames::new(
        ScreenFrames::DEFAULT_RATE,
        ScreenFrames::DEFAULT_SCALE,
        || async { Ok(None) },
    )
    .unwrap();

    // When / Then there are no frames and no error
    assert_eq!(take(frames.start(), 1).await.unwrap(), Vec::new());
}

#[tokio::test(start_paused = true)]
async fn the_stream_waits_for_the_device_to_come() {
    // Given a driver that is not there yet
    let driver = FrameDriver::new(Duration::ZERO);
    let arrived = Arc::new(AtomicBool::new(false));
    let frames = ScreenFrames::new(100.0, ScreenFrames::DEFAULT_SCALE, {
        let (driver, arrived) = (ui_driver(&driver), arrived.clone());
        move || {
            let (driver, arrived) = (driver.clone(), arrived.clone());
            async move {
                while !arrived.load(Ordering::SeqCst) {
                    sleep(Duration::from_millis(5)).await;
                }
                Ok(Some(driver))
            }
        }
    })
    .unwrap();

    // When frames are taken and the driver arrives later
    let taking = tokio::spawn(async move { take(frames.start(), 2).await });
    sleep(Duration::from_millis(50)).await;
    assert_eq!(driver.starts(), Vec::new());
    arrived.store(true, Ordering::SeqCst);

    // Then they come
    assert_eq!(taking.await.unwrap().unwrap().len(), 2);
}

#[tokio::test(start_paused = true)]
async fn a_driver_gone_on_purpose_ends_the_stream_without_an_error() {
    // Given a driver that stops answering, and a device that then says it has stopped
    let gone = CrampetError::new(Code::DriverUnavailable, "Can't reach the driver");
    let driver = FrameDriver::failing(Duration::from_millis(2), move |call| {
        (call >= 3).then(|| gone.clone())
    });
    let asked = Arc::new(AtomicUsize::new(0));
    let frames = ScreenFrames::new(50.0, ScreenFrames::DEFAULT_SCALE, {
        let driver: Arc<dyn UiDriver> = ui_driver(&driver);
        move || {
            let first = asked.fetch_add(1, Ordering::SeqCst) == 0;
            let driver = driver.clone();
            async move { Ok(first.then_some(driver)) }
        }
    })
    .unwrap();

    // When reading to the end
    let mut frames = frames.start();
    let mut received = 0;
    while let Some(frame) = frames.next().await {
        frame.unwrap();
        received += 1;
    }

    // Then the frames were all fine
    assert_eq!(received, 3);
}

#[test]
fn a_rate_or_scale_out_of_range_is_refused() {
    for (rate, scale) in [
        (0.0, 0.5),
        (-1.0, 0.5),
        (f64::INFINITY, 0.5),
        (8.0, 0.0),
        (8.0, 1.5),
    ] {
        // When asking for such frames
        let error = ScreenFrames::of(ui_driver(&FrameDriver::new(Duration::ZERO)), rate, scale)
            .unwrap_err();

        // Then they're refused, the values printed as Swift's `Double` does
        assert_eq!(error.code, Code::InvalidArguments, "{rate}, {scale}");
        assert_eq!(
            error.message,
            format!("Frames need a rate above 0 and a scale in (0, 1], not {rate:?} and {scale:?}")
        );
    }
}

/// Polling has stopped: no request starts later, and none is still running.
async fn expect_polling_stopped(driver: &FrameDriver) {
    sleep(Duration::from_millis(100)).await;
    let settled = driver.starts().len();
    sleep(Duration::from_millis(150)).await;
    assert_eq!(driver.starts().len(), settled);
    assert_eq!(driver.in_flight(), 0);
}
