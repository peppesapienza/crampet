//! `/v1/screen/frame`: a stream polled at ~7 fps while the fixture's flows run, and (when asked) the
//! runner's memory over a long one. The rate and the main-actor fallback are `one_driver` scenarios.
//!
//!     CRAMPET_E2E=1 CRAMPET_E2E_FRAME_SOAK_MINUTES=5 cargo nextest run -p crampet-device-ios \
//!         --test e2e runner_memory --run-ignored all --no-capture

use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::fmt;
use std::future::Future;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant, SystemTime};

use crampet_device::{
    DeviceFrame, DeviceId, DeviceLifecycle, DeviceSession, ScreenFrames, UiDriver,
};
use crampet_device_ios::{IosRules, SimctlLifecycle};
use crampet_driver_api::commands::ScreenFrameCommand;
use crampet_driver_api::{FrameCapture, FramePayload, ScreenFrame};
use crampet_driver_client::{DriverClient, HttpUiDriver};
use crampet_execution::{AppUnderTest, Configuration, RunResultStatus, Runner, Variables};
use crampet_flows::{Flow, FlowRepository};
use crampet_persistence::FlowFiles;
use crampet_primitives::{CrampetError, Platform};
use crampet_processes::{ProcessCommand, ProcessRunner, ProcessRunning};
use crampet_projects::SecretProvider;
use crampet_secrets::EnvSecretProvider;

use crate::support::{
    APP_ID, Fixture, SIGNED_IN, Scenario, button, device_spec, driver_build, driver_process,
    enabled, fixture, fixture_build, id, run_driver, run_on_one_driver, tap,
};

fn soak_minutes() -> Option<u64> {
    std::env::var("CRAMPET_E2E_FRAME_SOAK_MINUTES")
        .ok()
        .and_then(|minutes| minutes.parse().ok())
}

/// The fixture's test user, with the password secret unless
/// the environment sets its own.
fn variables() -> Variables {
    let mut environment = BTreeMap::from([(
        "SECRET_TEST_USER_PASSWORD".to_owned(),
        "e2e-password".to_owned(),
    )]);
    environment.extend(std::env::vars());
    let secrets = Arc::new(EnvSecretProvider::new(environment));
    Variables::new(
        HashMap::from([("TEST_USER_EMAIL".to_owned(), "qa@example.com".to_owned())]),
        "e2e",
        "e2e",
        Platform::Ios,
        move |name| {
            let secrets = secrets.clone();
            async move { secrets.secret(&name).await }
        },
    )
}

/// The golden path of a run, on every flow; off the main thread, frames cost it nothing.
#[tokio::test(flavor = "multi_thread")]
#[ignore = "needs a simulator: CRAMPET_E2E=1"]
async fn the_fixtures_flows_pass_while_frames_stream() {
    if !enabled() {
        return;
    }
    // Given the fixture's flows, and a driver on a booted simulator
    let library = FlowFiles::new(fixture().join(".crampet/flows"))
        .library()
        .await
        .unwrap();
    let flows = library.selecting(&[], &[], None).unwrap().flows;
    let lifecycle = Arc::new(SimctlLifecycle::new(ProcessRunner::default()));
    let device = lifecycle.boot(&device_spec(), &()).await.unwrap().info.id;
    let app = fixture_build().await.artifact;
    lifecycle.install(&app, &device).await.unwrap();
    let runner = Runner::new(
        AppUnderTest {
            app_id: APP_ID.into(),
            build: app,
            is_newly_installed: false,
        },
        device.clone(),
        lifecycle,
        Arc::new(library),
        Configuration::default(),
    );
    let process = driver_process(&driver_build().await, &device, "driver-screen-frames.log");

    // When they run while a host polls the screen
    let every = Some(Duration::from_millis(140));
    let (failures, stream) = run_driver(&process, |client| async move {
        let driver: Arc<dyn UiDriver> = Arc::new(HttpUiDriver::new(client.clone(), IosRules));
        let running = run_every(&flows, &runner, &driver);
        Ok(streaming(&client, FramePayload::default(), every, running).await)
    })
    .await
    .unwrap();
    println!("▸ stream: {stream}");

    // Then every flow passes
    assert_eq!(failures, Vec::<String>::new());

    // And the frames kept coming, portrait JPEGs captured off the main thread
    assert_eq!(stream.failures, Vec::<String>::new());
    assert!(stream.fps() >= 4.0, "a host polls at ~7 fps: {stream}");
    assert_eq!(stream.captures, BTreeSet::from(["offMain"]));
    assert!(stream.all_jpeg);
    let sizes: Vec<_> = stream.sizes.into_iter().collect();
    assert!(
        matches!(sizes[..], [(width, height)] if width < height),
        "{sizes:?}"
    );
}

/// Runs the flows one after another and says which didn't pass, and why.
async fn run_every(flows: &[Flow], runner: &Runner, driver: &Arc<dyn UiDriver>) -> Vec<String> {
    let variables = variables();
    let mut failures = Vec::new();
    for flow in flows {
        let session = DeviceSession::new(APP_ID, driver.clone());
        let result = runner.run(flow, &session, &variables, &|_| {}).await;
        println!(
            "▸ {}: {:?} in {:?}",
            flow.id, result.status, result.duration
        );
        if result.status != RunResultStatus::Passed {
            failures.push(format!("{}: {:?}", flow.id, result.divergence));
        }
    }
    failures
}

/// `ScreenFrames` over the real driver, with two requests in flight.
pub async fn arrive_in_order_at_the_rate(fixture: Fixture) -> Result<(), CrampetError> {
    // Given frames asked for at 10 fps, about all the capture allows
    let mut frames = ScreenFrames::of(fixture.driver, 10.0, 0.5)?.start();

    // When 20 have come
    let mut received: Vec<DeviceFrame> = Vec::new();
    let mut start = None;
    while received.len() < 20 {
        let frame = frames.next().await.expect("the stream goes on")?;
        start.get_or_insert_with(Instant::now);
        received.push(frame);
    }

    // Then they're near that rate, in the order they were captured
    let fps = 19.0 / start.expect("a frame").elapsed().as_secs_f64();
    assert!((4.0..=10.5).contains(&fps), "{fps} fps at a requested 10");
    assert!(
        received
            .windows(2)
            .all(|pair| pair[0].captured_at < pair[1].captured_at)
    );
    Ok(())
}

/// The fallback captures on the main actor: 2 fps at most, and never while a command runs.
pub async fn fall_back_between_commands(fixture: Fixture) -> Result<(), CrampetError> {
    // Given the fallback, and a screen nothing acts on
    let client = &fixture.client;
    let fallback = FramePayload {
        scale: 0.33,
        quality: 0.5,
        capture: FrameCapture::MainActor,
    };

    // When frames are asked for as fast as they come
    let deadline = Instant::now() + Duration::from_secs(2);
    let idle = stream(client, &fallback, None, &|| Instant::now() < deadline).await;

    // Then they're half a second apart (`capturedAt` travels in whole milliseconds)
    assert_eq!(idle.failures, Vec::<String>::new());
    assert_eq!(idle.captures, BTreeSet::from(["mainActor"]));
    let intervals = idle.intervals();
    assert_ne!(intervals, [] as [f64; 0]);
    assert!(
        intervals.iter().all(|&apart| apart >= 0.49),
        "{intervals:?}"
    );

    // When a command follows another
    let (acts, busy) = streaming(client, fallback, None, open_and_close_twice(&fixture)).await;
    let acts = acts?;

    // Then frames still come, and none while one runs. The host's view of an act is a little wider
    // than the driver's: 50 ms each side.
    assert_eq!(busy.failures, Vec::<String>::new());
    assert_ne!(busy.captured_at, [] as [std::time::SystemTime; 0]);
    let margin = Duration::from_millis(50);
    let during = busy.captured_at.iter().filter(|&&at| {
        acts.iter()
            .any(|&(start, end)| at > start + margin && at + margin < end)
    });
    assert_eq!(during.count(), 0, "captured while an act ran");
    Ok(())
}

/// Taps back to back; when each started and ended.
async fn open_and_close_twice(
    fixture: &Fixture,
) -> Result<Vec<(SystemTime, SystemTime)>, CrampetError> {
    let (open, close) = (button("Show details"), id("details.close"));
    let mut acts = Vec::new();
    for target in [&open, &close, &open, &close] {
        let start = SystemTime::now();
        tap(&fixture.driver, target).await?;
        acts.push((start, SystemTime::now()));
    }
    Ok(acts)
}

/// A diagnostic, off unless `CRAMPET_E2E_FRAME_SOAK_MINUTES` says how long.
#[tokio::test(flavor = "multi_thread")]
#[ignore = "needs a simulator: CRAMPET_E2E=1 and CRAMPET_E2E_FRAME_SOAK_MINUTES"]
async fn runner_memory_stays_flat_over_a_long_stream() {
    let Some(minutes) = soak_minutes().filter(|_| enabled()) else {
        return;
    };
    let soak = move |fixture: Fixture| async move {
        // Given the runner's process
        let pid = runner_pid(&fixture.device).await?.expect("the runner");

        // When frames stream as fast as they come
        let sampling = sample_memory(pid, Duration::from_secs(minutes * 60));
        let (samples, stream) =
            streaming(&fixture.client, FramePayload::default(), None, sampling).await;
        let samples = samples?;
        println!("▸ {minutes} min stream: {stream}");

        // Then its memory stays flat once it has warmed up
        assert_eq!(stream.failures, Vec::<String>::new());
        let warm = samples.iter().find(|(seconds, _)| *seconds >= 60);
        let (warm, last) = (warm.or(samples.last()), samples.last());
        let grown = last.expect("a sample").1 - warm.expect("a sample").1;
        assert!(grown < 20.0, "the runner grew {grown} MB");
        Ok(())
    };
    run_on_one_driver(
        vec![Scenario::new("frame soak", SIGNED_IN, soak)],
        "driver-frames-soak.log",
    )
    .await;
}

/// The process's memory in MB every 30 s, each with the seconds since the start.
async fn sample_memory(pid: u32, duration: Duration) -> Result<Vec<(u64, f64)>, CrampetError> {
    let start = Instant::now();
    let mut samples = Vec::new();
    while start.elapsed() < duration {
        if let Some(memory) = resident_mb(pid).await? {
            samples.push((start.elapsed().as_secs(), memory));
            println!("▸ {:?}: runner RSS {memory:.1} MB", start.elapsed());
        }
        tokio::time::sleep(Duration::from_secs(30)).await;
    }
    Ok(samples)
}

/// The `CrampetDriver` runner on `device`: the simulator's processes run on the Mac, with the
/// device's UDID in their path.
async fn runner_pid(device: &DeviceId) -> Result<Option<u32>, CrampetError> {
    let pattern = format!("{device}.*CrampetDriverUITests-Runner");
    let command = ProcessCommand::new("/usr/bin/pgrep", ["-f", pattern.as_str()]);
    let output = ProcessRunner::default()
        .run(&command, Some(Duration::from_secs(20)), false)
        .await?;
    Ok(output
        .stdout_text()
        .lines()
        .next()
        .and_then(|pid| pid.trim().parse().ok()))
}

async fn resident_mb(pid: u32) -> Result<Option<f64>, CrampetError> {
    let pid = pid.to_string();
    let command = ProcessCommand::new("/bin/ps", ["-o", "rss=", "-p", pid.as_str()]);
    let output = ProcessRunner::default()
        .run(&command, Some(Duration::from_secs(20)), false)
        .await?;
    Ok(output
        .stdout_text()
        .trim()
        .parse::<f64>()
        .ok()
        .map(|kb| kb / 1024.0))
}

/// What a host saw of a frame stream.
#[derive(Debug, Default)]
struct StreamedFrames {
    failures: Vec<String>,
    captures: BTreeSet<&'static str>,
    sizes: BTreeSet<(i64, i64)>,
    all_jpeg: bool,
    captured_at: Vec<SystemTime>,
    capture_ms: Vec<i64>,
    bytes: usize,
    duration: Duration,
}

impl StreamedFrames {
    #[expect(clippy::cast_precision_loss, reason = "a few hundred frames")]
    fn fps(&self) -> f64 {
        self.captured_at.len() as f64 / self.duration.as_secs_f64().max(0.001)
    }

    /// Seconds between consecutive captures.
    fn intervals(&self) -> Vec<f64> {
        self.captured_at
            .windows(2)
            .map(|pair| {
                pair[1]
                    .duration_since(pair[0])
                    .map_or(0.0, |interval| interval.as_secs_f64())
            })
            .collect()
    }

    fn add(&mut self, frame: &ScreenFrame) {
        self.captures.insert(frame.capture.as_str());
        self.sizes.insert((frame.width, frame.height));
        self.all_jpeg = self.all_jpeg && frame.jpeg.starts_with(&[0xFF, 0xD8]);
        self.captured_at.push(frame.captured_at);
        self.capture_ms.push(frame.capture_ms);
        self.bytes += frame.jpeg.len();
    }
}

impl fmt::Display for StreamedFrames {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let mut capture = self.capture_ms.clone();
        capture.sort_unstable();
        let p50 = capture.get(capture.len() / 2).copied().unwrap_or(0);
        let count = self.captured_at.len();
        let each = self.bytes.checked_div(count).unwrap_or(0) / 1024;
        let sizes: Vec<String> = self
            .sizes
            .iter()
            .map(|(width, height)| format!("{width}×{height}"))
            .collect();
        write!(
            f,
            "{count} frames in {:?} ({:.1} fps), {each} KB each, capture p50 {p50} ms, \
             {} failed, sizes {sizes:?}",
            self.duration,
            self.fps(),
            self.failures.len()
        )
    }
}

/// Streams frames while `work` runs; the stream stops when it returns.
async fn streaming<T>(
    client: &DriverClient,
    payload: FramePayload,
    every: Option<Duration>,
    work: impl Future<Output = T>,
) -> (T, StreamedFrames) {
    let done = AtomicBool::new(false);
    let working = async {
        let value = work.await;
        done.store(true, Ordering::SeqCst);
        value
    };
    let running = || !done.load(Ordering::SeqCst);
    tokio::join!(working, stream(client, &payload, every, &running))
}

/// Polls frames, one request in flight, starting one every `every` (or as fast as they come)
/// while `running` holds.
async fn stream(
    client: &DriverClient,
    payload: &FramePayload,
    every: Option<Duration>,
    running: &(dyn Fn() -> bool + Sync),
) -> StreamedFrames {
    let mut streamed = StreamedFrames {
        all_jpeg: true,
        ..StreamedFrames::default()
    };
    let start = Instant::now();
    while running() {
        let begin = Instant::now();
        match client
            .send_raw(ScreenFrameCommand, *payload, Some(Duration::from_secs(10)))
            .await
        {
            Ok(frame) => streamed.add(&frame),
            Err(error) => streamed.failures.push(format!(
                "at {} s: {}",
                start.elapsed().as_secs(),
                error.line()
            )),
        }
        if let Some(every) = every {
            tokio::time::sleep_until((begin + every).into()).await;
        }
    }
    streamed.duration = start.elapsed();
    streamed
}
