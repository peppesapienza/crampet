//! Supervision without a simulator. The fake runner "launches" an
//! in-process driver serving health and shutdown on the port and token passed through the
//! environment.

use std::sync::{Arc, Mutex};
use std::time::Duration;

use crampet_device::{DeviceClaim, DeviceId};
use crampet_driver_api::commands::{self, HealthCommand};
use crampet_driver_api::{
    DriverError, DriverErrorCode, DriverResponse, EmptyPayload, HealthInfo, environment,
};
use crampet_http::{HttpRequest, HttpResponse, HttpServer};
use crampet_primitives::error::Code;
use crampet_primitives::{MODEL_KEY_VARIABLES, Platform, SecretRedaction};
use crampet_processes::{ProcessCommand, RunningProcess};

use super::super::{DriverProcess, DriverProcessState};
use crate::test_support::{
    ExitSignal, FakeProcessRunner, FakeRunningProcess, SIGINT, Temporary, write,
};

fn make_process(
    runner: &FakeProcessRunner,
    log: &Temporary,
    redaction: SecretRedaction,
    start_timeout: Duration,
) -> DriverProcess {
    DriverProcess::new(
        "/cache/Products/CrampetDriver.xctestrun",
        DeviceId::new("UDID-1"),
        &log.0,
    )
    .redacting(redaction)
    .with_runner(runner.clone())
    .with_timing(start_timeout, Duration::from_millis(50))
}

fn process_with(runner: &FakeProcessRunner, log: &Temporary) -> DriverProcess {
    make_process(
        runner,
        log,
        SecretRedaction::none(),
        Duration::from_secs(10),
    )
}

fn port_of(client: &crampet_driver_client::DriverClient) -> String {
    client.base_url().rsplit(':').next().unwrap().to_owned()
}

#[tokio::test(flavor = "multi_thread")]
async fn start_launches_the_driver_and_waits_until_healthy() {
    let log = Temporary::path("crampet-driver.log");
    let drivers = Drivers::default();
    let runner = drivers.runner();
    let process = process_with(&runner, &log);
    assert_eq!(process.state(), DriverProcessState::Idle);

    let client = process.start().await.unwrap().unwrap();
    assert_eq!(process.state(), DriverProcessState::Ready);
    let health = client
        .send(HealthCommand, EmptyPayload {}, None)
        .await
        .unwrap();
    assert_eq!(health.device_name, "In-process driver");
    assert_eq!(
        process.health().unwrap().supported_commands,
        ["/v1/health", "/v1/shutdown"]
    );

    let command = runner.commands()[0].clone();
    assert_eq!(command.executable.to_str(), Some("/usr/bin/xcrun"));
    assert_eq!(command.withheld_variables, MODEL_KEY_VARIABLES);
    assert_eq!(
        command.arguments,
        [
            "xcodebuild",
            "test-without-building",
            "-xctestrun",
            "/cache/Products/CrampetDriver.xctestrun",
            "-destination",
            "id=UDID-1",
            "-only-testing:CrampetDriverUITests/CrampetDriverUITests/testServe",
        ]
    );
    assert_eq!(
        command.environment.get("TEST_RUNNER_CRAMPET_DRIVER_PORT"),
        Some(&port_of(&client))
    );
    assert!(
        command
            .environment
            .get("TEST_RUNNER_CRAMPET_DRIVER_TOKEN")
            .map_or(0, String::len)
            >= 32
    );

    process.start().await.unwrap();
    assert_eq!(
        runner.commands().len(),
        1,
        "start() on a ready driver reuses it"
    );

    process.stop().await;
    assert_eq!(process.state(), DriverProcessState::Stopped);
    assert!(process.client().is_none());
    assert!(process.health().is_none());
    let last = drivers.last().unwrap();
    assert_eq!(last.shutdowns(), 1);
    assert_eq!(
        last.signals(),
        Vec::<i32>::new(),
        "a clean shutdown needs no signal"
    );
}

#[tokio::test]
async fn the_log_shows_secrets_xctest_cut_short_by_name() {
    let log = Temporary::path("crampet-driver.log");
    let runner = FakeProcessRunner::starting(|_, _| {
        let process = FakeRunningProcess::default();
        process.exit.finish(65);
        Ok(Box::new(process))
    });
    let process = make_process(
        &runner,
        &log,
        SecretRedaction::new([("P", "0123456789abcdefghij")]),
        Duration::from_secs(10),
    );

    let _ = process.start().await;
    let redaction = runner.redactions()[0].clone();
    assert_eq!(
        redaction.redacting("Type '0123456789abcdefgh...' into TextField"),
        "Type '${secrets.P}...' into TextField"
    );
}

#[tokio::test]
async fn exit_before_healthy_is_driver_start_failed() {
    let log = Temporary::path("crampet-driver.log");
    write(
        log.0.parent().unwrap(),
        log.0.file_name().unwrap().to_str().unwrap(),
        "Testing failed:\n\tCrampetDriverUITests-Runner encountered an error\n",
    );
    let runner = FakeProcessRunner::starting(|_, _| {
        let process = FakeRunningProcess::default();
        let exit = process.exit.clone();
        tokio::spawn(async move {
            tokio::time::sleep(Duration::from_millis(100)).await;
            exit.finish(65);
        });
        Ok(Box::new(process))
    });
    let process = process_with(&runner, &log);

    let error = process.start().await.unwrap_err();
    assert_eq!(error.code, Code::DriverStartFailed);
    assert!(error.message.contains("status 65"), "{}", error.message);
    let hint = error.hint.unwrap_or_default();
    assert!(hint.contains(log.0.to_str().unwrap()), "{hint}");
    assert!(hint.contains("encountered an error"), "{hint}");
    assert_eq!(process.state(), DriverProcessState::Exited(65));
}

#[tokio::test]
async fn not_healthy_in_time_is_driver_start_failed_and_stops_the_process() {
    let log = Temporary::path("crampet-driver.log");
    let signals = Arc::new(Mutex::new(Vec::new()));
    let runner = {
        let signals = signals.clone();
        FakeProcessRunner::starting(move |_, _| {
            let signals = signals.clone();
            Ok(Box::new(FakeRunningProcess::on_signal(move |signal| {
                signals.lock().unwrap().push(signal);
            })))
        })
    };
    let process = make_process(
        &runner,
        &log,
        SecretRedaction::none(),
        Duration::from_millis(400),
    );

    let error = process.start().await.unwrap_err();
    assert_eq!(error.code, Code::DriverStartFailed);
    assert!(
        error.message.contains("didn't become healthy"),
        "{}",
        error.message
    );
    assert_eq!(*signals.lock().unwrap(), [SIGINT]);
    assert_eq!(process.state(), DriverProcessState::Stopped);
}

/// Not in Swift, where the start threw `CancellationError`: cancelling isn't an error (13 §5).
#[tokio::test(flavor = "multi_thread")]
async fn stop_during_start_ends_it_without_an_error() {
    let log = Temporary::path("crampet-driver.log");
    let signals = Arc::new(Mutex::new(Vec::new()));
    let runner = {
        let signals = signals.clone();
        FakeProcessRunner::starting(move |_, _| {
            let signals = signals.clone();
            Ok(Box::new(FakeRunningProcess::on_signal(move |signal| {
                signals.lock().unwrap().push(signal);
            })))
        })
    };
    let process = Arc::new(process_with(&runner, &log));
    let starting = {
        let process = process.clone();
        tokio::spawn(async move { process.start().await })
    };
    tokio::time::sleep(Duration::from_millis(200)).await;
    assert_eq!(process.state(), DriverProcessState::Starting);

    process.stop().await;
    assert!(starting.await.unwrap().unwrap().is_none());
    assert_eq!(process.state(), DriverProcessState::Stopped);
    assert_eq!(*signals.lock().unwrap(), [SIGINT]);
}

#[tokio::test(flavor = "multi_thread")]
async fn other_protocol_version_is_refused() {
    let log = Temporary::path("crampet-driver.log");
    let drivers = Drivers::speaking(commands::VERSION + 1);
    let process = process_with(&drivers.runner(), &log);

    let error = process.start().await.unwrap_err();
    assert_eq!(error.code, Code::DriverProtocolMismatch);
    assert_eq!(process.state(), DriverProcessState::Stopped);
}

#[tokio::test(flavor = "multi_thread")]
async fn unexpected_exit_is_observed() {
    let log = Temporary::path("crampet-driver.log");
    let drivers = Drivers::default();
    let process = process_with(&drivers.runner(), &log);
    process.start().await.unwrap();

    drivers.last().unwrap().crash(1);
    let deadline = tokio::time::Instant::now() + Duration::from_secs(2);
    while process.state() != DriverProcessState::Exited(1) {
        assert!(
            tokio::time::Instant::now() < deadline,
            "state is {:?}",
            process.state()
        );
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    assert!(process.client().is_none());
}

#[tokio::test(flavor = "multi_thread")]
async fn restart_launches_a_fresh_driver() {
    let log = Temporary::path("crampet-driver.log");
    let runner = Drivers::default().runner();
    let process = process_with(&runner, &log);

    let first = process.start().await.unwrap().unwrap();
    let second = process.restart().await.unwrap().unwrap();
    assert_ne!(first.base_url(), second.base_url());
    assert_eq!(runner.commands().len(), 2);
    assert_eq!(process.state(), DriverProcessState::Ready);
    let health = second
        .send(HealthCommand, EmptyPayload {}, None)
        .await
        .unwrap();
    assert_eq!(health.protocol_version, commands::VERSION);
    process.stop().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn answers_until_the_driver_is_gone() {
    let log = Temporary::path("crampet-driver.log");
    let drivers = Drivers::default();
    let process = process_with(&drivers.runner(), &log);
    assert!(!process.answers().await, "not started");

    process.start().await.unwrap();
    assert!(process.answers().await);

    drivers.last().unwrap().server.stop();
    assert!(!process.answers().await, "running, but deaf");
    let stopping = tokio::time::Instant::now();
    process.stop().await;
    assert!(
        stopping.elapsed() < Duration::from_secs(10),
        "no wait for a shutdown it can't hear"
    );
    assert!(process.log_to(None).is_err(), "nothing to log");
}

/// Notes when the session says it's ending and when it lets go of the device.
#[derive(Debug)]
struct NotedClaim(Arc<Mutex<Vec<&'static str>>>);

impl DeviceClaim for NotedClaim {
    fn ending(&self) {
        self.0.lock().unwrap().push("ending");
    }
}

impl Drop for NotedClaim {
    fn drop(&mut self) {
        self.0.lock().unwrap().push("free");
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn the_device_is_held_until_the_driver_has_stopped() {
    let log = Temporary::path("crampet-driver.log");
    let notes = Arc::new(Mutex::new(Vec::new()));
    let drivers = Drivers::default();
    let process =
        process_with(&drivers.runner(), &log).claiming(Arc::new(NotedClaim(notes.clone())));

    process.start().await.unwrap();
    process.restart().await.unwrap();
    assert!(notes.lock().unwrap().is_empty(), "a restart keeps it");

    process.stop().await;
    assert_eq!(*notes.lock().unwrap(), ["ending", "free"]);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_dropped_start_frees_the_device_once_its_driver_has_stopped() {
    let log = Temporary::path("crampet-driver.log");
    let notes = Arc::new(Mutex::new(Vec::new()));
    let runner = {
        let notes = notes.clone();
        FakeProcessRunner::starting(move |_, _| {
            let notes = notes.clone();
            Ok(Box::new(FakeRunningProcess::on_signal(move |_| {
                notes.lock().unwrap().push("driver stopped");
            })))
        })
    };
    let process = process_with(&runner, &log).claiming(Arc::new(NotedClaim(notes.clone())));

    let start = tokio::time::timeout(Duration::from_millis(200), process.start()).await;
    assert!(start.is_err(), "still starting");
    drop(process);

    let deadline = tokio::time::Instant::now() + Duration::from_secs(2);
    while notes.lock().unwrap().last() != Some(&"free") {
        assert!(tokio::time::Instant::now() < deadline, "never let go");
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    assert_eq!(*notes.lock().unwrap(), ["ending", "driver stopped", "free"]);
}

/// Launches `InProcessDriver`s and remembers them.
#[derive(Debug, Clone)]
struct Drivers {
    protocol_version: i64,
    launched: Arc<Mutex<Vec<Arc<InProcessDriver>>>>,
}

impl Default for Drivers {
    fn default() -> Self {
        Self::speaking(commands::VERSION)
    }
}

impl Drivers {
    fn speaking(protocol_version: i64) -> Self {
        Self {
            protocol_version,
            launched: Arc::default(),
        }
    }

    /// A runner whose every started process is a new `InProcessDriver`.
    fn runner(&self) -> FakeProcessRunner {
        let drivers = self.clone();
        FakeProcessRunner::starting(move |command, _| {
            let driver = Arc::new(InProcessDriver::new(command, drivers.protocol_version));
            drivers.launched.lock().unwrap().push(driver.clone());
            Ok(Box::new(Launched(driver)))
        })
    }

    fn last(&self) -> Option<Arc<InProcessDriver>> {
        self.launched.lock().unwrap().last().cloned()
    }
}

/// Stands in for `xcodebuild test-without-building`: serves health and shutdown on the port and
/// token from `TEST_RUNNER_CRAMPET_DRIVER_PORT` / `_TOKEN`, after a short "cold start". A signal
/// stops it, like the real driver.
#[derive(Debug)]
struct InProcessDriver {
    process: FakeRunningProcess,
    server: Arc<HttpServer>,
    record: Arc<Record>,
}

#[derive(Debug, Default)]
struct Record {
    shutdowns: Mutex<usize>,
    signals: Mutex<Vec<i32>>,
}

impl InProcessDriver {
    fn new(command: &ProcessCommand, protocol_version: i64) -> Self {
        let variable = |name: &str| command.environment.get(&format!("TEST_RUNNER_{name}"));
        let port: u16 = variable(environment::PORT)
            .and_then(|port| port.parse().ok())
            .expect("a port in the environment");
        let token = variable(environment::TOKEN).cloned();
        let exit = ExitSignal::default();
        let record = Arc::new(Record::default());
        let server = {
            let (exit, record) = (exit.clone(), record.clone());
            Arc::new(HttpServer::new(port, move |request| {
                let answer = respond(&request, token.as_deref(), protocol_version, || {
                    *record.shutdowns.lock().unwrap() += 1;
                    let exit = exit.clone();
                    tokio::spawn(async move {
                        tokio::time::sleep(Duration::from_millis(50)).await;
                        exit.finish(0);
                    });
                });
                async move { answer }
            }))
        };
        let process = {
            let (server, record) = (server.clone(), record.clone());
            FakeRunningProcess::new(exit, move |signal| {
                record.signals.lock().unwrap().push(signal);
                server.stop();
            })
        };
        // A task of its own: the "cold start" outlives this call, as a launched process's would.
        let starting = server.clone();
        tokio::spawn(async move {
            tokio::time::sleep(Duration::from_millis(150)).await;
            let _ = starting.start().await;
        });
        Self {
            process,
            server,
            record,
        }
    }

    fn shutdowns(&self) -> usize {
        *self.record.shutdowns.lock().unwrap()
    }

    fn signals(&self) -> Vec<i32> {
        self.record.signals.lock().unwrap().clone()
    }

    fn crash(&self, code: i32) {
        self.server.stop();
        self.process.exit.finish(code);
    }
}

/// `DriverRouter`'s answers to the two commands this driver handles, behind its bearer token.
fn respond(
    request: &HttpRequest,
    token: Option<&str>,
    protocol_version: i64,
    on_shutdown: impl FnOnce(),
) -> HttpResponse {
    let json = |status: u16, body: Vec<u8>| {
        HttpResponse::new(status)
            .with_header("Content-Type", "application/json")
            .with_body(body)
    };
    let failure = |status: u16, code: DriverErrorCode, message: &str| {
        let body = DriverResponse::<EmptyPayload>::failure(DriverError::new(code, message));
        json(status, serde_json::to_vec(&body).unwrap())
    };
    if let Some(token) = token
        && request.headers.get("authorization") != Some(&format!("Bearer {token}"))
    {
        return failure(401, DriverErrorCode::Unauthorized, "Missing or wrong token");
    }
    let body = match request.path.as_str() {
        "/v1/health" => serde_json::to_vec(&DriverResponse::success(HealthInfo {
            protocol_version,
            driver_version: "test".into(),
            platform: Platform::Ios,
            os_version: "27.0".into(),
            device_name: "In-process driver".into(),
            uptime_ms: 0,
            supported_commands: vec!["/v1/health".into(), "/v1/shutdown".into()],
        })),
        "/v1/shutdown" => {
            on_shutdown();
            serde_json::to_vec(&DriverResponse::success(EmptyPayload {}))
        }
        other => {
            return failure(
                404,
                DriverErrorCode::UnknownCommand,
                &format!("No command at {other}"),
            );
        }
    };
    json(200, body.unwrap())
}

/// The started process: the driver's `FakeRunningProcess`, kept alive with its server.
#[derive(Debug)]
struct Launched(Arc<InProcessDriver>);

#[async_trait::async_trait]
impl RunningProcess for Launched {
    fn pid(&self) -> u32 {
        self.0.process.pid()
    }

    fn is_running(&self) -> bool {
        self.0.process.is_running()
    }

    fn interrupt(&self) {
        self.0.process.interrupt();
    }

    fn terminate(&self) {
        self.0.process.terminate();
    }

    fn kill(&self) {
        self.0.process.kill();
    }

    async fn wait_for_exit(&self) -> i32 {
        self.0.process.wait_for_exit().await
    }
}
