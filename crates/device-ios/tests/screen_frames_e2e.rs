//! `ScreenFramesE2ETests`: `/v1/screen/frame` on a simulator: a stream polled at ~7 fps while
//! the fixture's flows run, the main-actor fallback, and (when asked) the runner's memory over a
//! long stream.
//!
//!     CRAMPET_E2E=1 cargo nextest run -p crampet-device-ios --test screen_frames_e2e --run-ignored all
//!     CRAMPET_E2E=1 CRAMPET_E2E_FRAME_SOAK_MINUTES=5 cargo nextest run … runner_memory
#![cfg(target_os = "macos")]

mod support;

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
use crampet_driver_api::commands::{ActCommand, HealthCommand, ScreenFrameCommand};
use crampet_driver_api::{
    ActAction, ActPayload, ActTarget, DriverEndpoint, ElementQuery, ElementType, EmptyPayload,
    FrameCapture, FramePayload, ScreenFrame,
};
use crampet_driver_client::{DriverClient, HttpUiDriver};
use crampet_execution::{AppUnderTest, Configuration, Runner, Variables};
use crampet_flows::FlowRepository;
use crampet_persistence::FlowFiles;
use crampet_primitives::{CrampetError, Platform};
use crampet_processes::{ProcessCommand, ProcessRunner, ProcessRunning};
use crampet_projects::SecretProvider;
use crampet_secrets::EnvSecretProvider;
use support::{APP_ID, device_spec, driver_build, driver_process, enabled, fixture, fixture_build};

const SIGNED_IN: [&str; 2] = ["-crampetSkipLogin", "-crampetDisableAnimations"];

fn soak_minutes() -> Option<u64> {
    std::env::var("CRAMPET_E2E_FRAME_SOAK_MINUTES")
        .ok()
        .and_then(|minutes| minutes.parse().ok())
}

/// `FixtureFlowsE2ETests.variables`: the fixture's test user, with the password secret unless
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

/// Off the main thread, frames cost the deterministic path nothing: every flow stays green.
#[tokio::test(flavor = "multi_thread")]
#[ignore = "needs a simulator: CRAMPET_E2E=1"]
async fn frames_stream_while_the_fixture_flows_run() {
    if !enabled() {
        return;
    }
    let library = FlowFiles::new(fixture().join(".crampet/flows"))
        .library()
        .await
        .unwrap();
    let flows = library.selecting(&[], &[], None).unwrap().flows;
    let lifecycle = Arc::new(SimctlLifecycle::new(ProcessRunner::default()));
    let booted = lifecycle.boot(&device_spec(), &()).await.unwrap();
    let device = booted.info.id.clone();
    let product = driver_build().await;
    let app = fixture_build().await.artifact;
    lifecycle.install(&app, &device).await.unwrap();
    let process = driver_process(&product, &device, "driver-screen-frames.log");
    let client = process.start().await.unwrap().unwrap();

    let checked = async {
        let health = client.send(HealthCommand, EmptyPayload {}, None).await?;
        assert!(
            health
                .supported_commands
                .iter()
                .any(|command| command == ScreenFrameCommand::PATH)
        );

        let runner = Runner::new(
            AppUnderTest {
                app_id: APP_ID.into(),
                build: app.clone(),
                is_newly_installed: false,
            },
            device.clone(),
            lifecycle.clone(),
            Arc::new(library.clone()),
            Configuration::default(),
        );
        let driver: Arc<dyn UiDriver> = Arc::new(HttpUiDriver::new(client.clone(), IosRules));
        let variables = variables();
        let every = Some(Duration::from_millis(140));
        let (passed, stream) = streaming(&client, FramePayload::default(), every, async {
            let mut passed = 0;
            for flow in &flows {
                let session = DeviceSession::new(APP_ID, driver.clone());
                let result = runner.run(flow, &session, &variables, &|_| {}).await;
                println!(
                    "▸ {}: {:?} in {:?}",
                    flow.id.as_str(),
                    result.status,
                    result.duration
                );
                if let Some(divergence) = &result.divergence {
                    println!("  ✗ {}: {}", divergence.path, divergence.error.line());
                }
                if result.status == crampet_execution::RunResultStatus::Passed {
                    passed += 1;
                } else {
                    println!("  {} didn't pass", flow.id.as_str());
                }
            }
            passed
        })
        .await;
        println!("▸ {passed}/{} flows passed; stream: {stream}", flows.len());

        assert_eq!(passed, flows.len(), "every flow passes");
        assert_eq!(stream.failures, Vec::<String>::new());
        assert!(stream.fps() >= 5.0, "a host polls at ~7 fps");
        assert_eq!(stream.captures, BTreeSet::from(["offMain"]));
        assert!(stream.all_jpeg);
        assert_eq!(stream.sizes.len(), 1, "one size");
        let (width, height) = *stream.sizes.iter().next().expect("a size");
        assert!(width < height, "portrait");
        Ok::<_, CrampetError>(())
    }
    .await;
    process.stop().await;
    checked.unwrap();
}

/// `ScreenFrames` over the real driver: two requests in flight, JPEGs in capture order, near the
/// ~10 fps the capture allows.
#[tokio::test(flavor = "multi_thread")]
#[ignore = "needs a simulator: CRAMPET_E2E=1"]
async fn screen_frames_arrive_in_order_at_the_requested_rate() {
    if !enabled() {
        return;
    }
    support::with_fixture(
        &SIGNED_IN,
        false,
        None,
        "frames-rate",
        |client, _| async move {
            let driver: Arc<dyn UiDriver> = Arc::new(HttpUiDriver::new(client, IosRules));
            let mut frames = ScreenFrames::of(driver, 10.0, 0.5)?.start();
            let mut received: Vec<DeviceFrame> = Vec::new();
            let mut start = None;
            while let Some(frame) = frames.next().await {
                start.get_or_insert_with(Instant::now);
                received.push(frame?);
                if received.len() == 30 {
                    break;
                }
            }
            let seconds = start.expect("a frame").elapsed().as_secs_f64();
            #[expect(clippy::cast_precision_loss, reason = "a few hundred frames")]
            let fps = (received.len() - 1) as f64 / seconds;
            println!("▸ {} frames, {fps:.1} fps", received.len());

            assert_eq!(received.len(), 30);
            assert!((5.0..=10.5).contains(&fps), "{fps} fps at a requested 10");
            assert!(
                received
                    .iter()
                    .all(|frame| frame.jpeg.starts_with(&[0xFF, 0xD8]))
            );
            let sizes: Vec<_> = received.iter().map(|frame| frame.size).collect();
            assert!(sizes.windows(2).all(|pair| pair[0] == pair[1]), "one size");
            assert!(sizes[0].width < sizes[0].height);
            assert!(
                received
                    .windows(2)
                    .all(|pair| pair[0].captured_at < pair[1].captured_at)
            );
            Ok(())
        },
    )
    .await;
}

/// The fallback captures on the main actor: never more than 2 fps, and never while a command
/// runs, but still between back-to-back commands.
#[tokio::test(flavor = "multi_thread")]
#[ignore = "needs a simulator: CRAMPET_E2E=1"]
async fn main_actor_fallback_captures_only_between_commands() {
    if !enabled() {
        return;
    }
    support::with_fixture(
        &SIGNED_IN,
        false,
        None,
        "frames-fallback",
        |client, _| async move {
            let fallback = FramePayload {
                scale: 0.33,
                quality: 0.5,
                capture: FrameCapture::MainActor,
            };
            let deadline = Instant::now() + Duration::from_secs(3);
            let idle = stream(&client, &fallback, None, &|| Instant::now() < deadline).await;
            println!("▸ idle fallback: {idle}");
            assert_eq!(idle.failures, Vec::<String>::new());
            assert_eq!(idle.captures, BTreeSet::from(["mainActor"]));
            assert!(idle.fps() <= 2.2);
            // `capturedAt` travels in whole milliseconds.
            let intervals = idle.intervals();
            assert!(
                intervals.iter().all(|&interval| interval >= 0.49),
                "{intervals:?}"
            );

            let (acts, stream) = streaming(&client, fallback, None, async {
                let mut acts: Vec<(SystemTime, SystemTime)> = Vec::new();
                for _ in 0..4 {
                    for query in [
                        ElementQuery::by_label("Show details").of_type(ElementType::BUTTON),
                        ElementQuery::by_identifier("details.close"),
                    ] {
                        let start = SystemTime::now();
                        let target = ActTarget::Element {
                            query,
                            expected_frame: None,
                        };
                        let payload = ActPayload::new(APP_ID, target, ActAction::Tap {});
                        client.send(ActCommand, payload, None).await?;
                        acts.push((start, SystemTime::now()));
                    }
                }
                Ok::<_, CrampetError>(acts)
            })
            .await;
            let acts = acts?;
            println!("▸ fallback during acts: {stream}");
            assert_eq!(stream.failures, Vec::<String>::new());
            assert!(
                !stream.captured_at.is_empty(),
                "frames still come between commands"
            );
            // The host's view of an act is a little wider than the driver's: allow 50 ms each side.
            let margin = Duration::from_millis(50);
            let during: Vec<&SystemTime> = stream
                .captured_at
                .iter()
                .filter(|&&at| {
                    acts.iter()
                        .any(|&(start, end)| at > start + margin && at + margin < end)
                })
                .collect();
            assert_eq!(
                during,
                Vec::<&SystemTime>::new(),
                "captured while an act ran"
            );
            Ok(())
        },
    )
    .await;
}

/// The runner's RSS over an off-main stream as fast as it comes: flat, after warm-up. Runs only
/// with `CRAMPET_E2E_FRAME_SOAK_MINUTES`.
#[tokio::test(flavor = "multi_thread")]
#[ignore = "needs a simulator: CRAMPET_E2E=1 and CRAMPET_E2E_FRAME_SOAK_MINUTES"]
async fn runner_memory_stays_flat_over_a_long_stream() {
    let Some(minutes) = soak_minutes().filter(|_| enabled()) else {
        return;
    };
    support::with_fixture(
        &SIGNED_IN,
        false,
        None,
        "frames-soak",
        |client, device| async move {
            let pid = runner_pid(&device).await?.expect("the runner process");
            let (samples, stream) = streaming(&client, FramePayload::default(), None, async {
                let start = Instant::now();
                let mut samples: Vec<(u64, f64)> = Vec::new();
                while start.elapsed() < Duration::from_secs(minutes * 60) {
                    if let Some(rss) = resident_mb(pid).await? {
                        let seconds = start.elapsed().as_secs();
                        samples.push((seconds, rss));
                        println!("▸ {seconds} s: runner RSS {rss:.1} MB");
                    }
                    tokio::time::sleep(Duration::from_secs(30)).await;
                }
                Ok::<_, CrampetError>(samples)
            })
            .await;
            let samples = samples?;
            println!("▸ {minutes} min stream: {stream}");
            println!("▸ RSS samples (s, MB): {samples:?}");

            assert_eq!(stream.failures, Vec::<String>::new());
            let warm = samples
                .iter()
                .find(|(seconds, _)| *seconds >= 60)
                .or(samples.last())
                .expect("a sample");
            let last = samples.last().expect("a sample");
            assert!(last.1 - warm.1 < 20.0, "the runner's memory grew");
            Ok(())
        },
    )
    .await;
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
