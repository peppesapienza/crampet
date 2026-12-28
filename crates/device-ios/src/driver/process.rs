use std::collections::BTreeMap;
use std::fmt::Write;
use std::net::{Ipv4Addr, TcpListener};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, MutexGuard, Weak};
use std::time::{Duration, Instant};

use crampet_device::{DeviceClaim, DeviceId, DriverAddress};
use crampet_driver_api::commands::{self, HealthCommand, ShutdownCommand};
use crampet_driver_api::{EmptyPayload, HealthInfo, environment};
use crampet_driver_client::DriverClient;
use crampet_primitives::error::Code;
use crampet_primitives::{CrampetError, Secret, SecretRedaction};
use crampet_processes::{ProcessCommand, ProcessRunner, ProcessRunning, RunningProcess, StopGrace};
use tokio::sync::watch;

use super::SERVE_TEST;
use crate::toolchain::xcodebuild_command;
use crate::{elapsed_ms, swift_duration};

/// How long one `health` request gets.
const HEALTH_TIMEOUT: Duration = Duration::from_secs(2);

/// Launches and supervises one `CrampetDriver` on a booted simulator.
///
/// `start` picks a free loopback port and a random token, runs `xcodebuild
/// test-without-building -xctestrun … -only-testing:…/testServe` with them in
/// `TEST_RUNNER_CRAMPET_DRIVER_PORT` / `_TOKEN` (xcodebuild strips the prefix), logs its output to
/// `log` and polls `health` until the driver answers. `state` becomes `Exited(code)` if the
/// process dies on its own. Concurrent `start`s join one launch; `stop` cancels one in progress,
/// which ends it with `Ok(None)`: cancellation isn't an error (13 §5), where Swift's start threw
/// `CancellationError`. Dropping a `start` cancels it too, and stops the process.
#[derive(Debug)]
pub struct DriverProcess {
    pub xctestrun: PathBuf,
    pub device: DeviceId,
    pub log: PathBuf,
    /// What the log hides: `XCTest` logs every text it types, secrets included (boundary 7).
    redaction: SecretRedaction,
    /// The session's hold on the device, let go once the driver has stopped for good.
    claim: Mutex<Option<Arc<dyn DeviceClaim>>>,
    pub start_timeout: Duration,
    poll_interval: Duration,
    runner: Arc<dyn ProcessRunning>,
    shared: Arc<Mutex<Shared>>,
    /// Held for the whole of a launch, so a second `start` waits for the first and takes its
    /// outcome, and `stop` waits for a cancelled launch to wind down.
    starting: tokio::sync::Mutex<()>,
    /// Bumped by `stop` to cancel a launch in progress.
    cancel: watch::Sender<u64>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum DriverProcessState {
    Idle,
    Starting,
    Ready,
    /// The driver exited without being asked to (exit code, or 128 + signal).
    Exited(i32),
    Stopped,
}

#[derive(Debug)]
struct Shared {
    state: DriverProcessState,
    client: Option<DriverClient>,
    address: Option<DriverAddress>,
    health: Option<HealthInfo>,
    child: Option<Arc<dyn RunningProcess>>,
    generation: u64,
    /// How many launches have ended, and how the last one that didn't succeed did: what a
    /// `start` that waited for another launch answers.
    launches: u64,
    last_failure: Option<Unstarted>,
}

/// A launch that ended without a driver.
#[derive(Debug, Clone)]
enum Unstarted {
    Cancelled,
    Failed(CrampetError),
}

impl DriverProcess {
    /// The cold start of the spike was 9–12 s (`XCTest` boots the runner app), hence 60 s.
    pub const START_TIMEOUT: Duration = Duration::from_secs(60);

    pub fn new(xctestrun: impl Into<PathBuf>, device: DeviceId, log: impl Into<PathBuf>) -> Self {
        Self {
            xctestrun: xctestrun.into(),
            device,
            log: log.into(),
            redaction: SecretRedaction::none(),
            claim: Mutex::new(None),
            start_timeout: Self::START_TIMEOUT,
            poll_interval: Duration::from_millis(250),
            runner: Arc::new(ProcessRunner::default()),
            shared: Arc::new(Mutex::new(Shared {
                state: DriverProcessState::Idle,
                client: None,
                address: None,
                health: None,
                child: None,
                generation: 0,
                launches: 0,
                last_failure: None,
            })),
            starting: tokio::sync::Mutex::new(()),
            cancel: watch::Sender::new(0),
        }
    }

    #[must_use]
    pub fn redacting(mut self, redaction: SecretRedaction) -> Self {
        self.redaction = redaction;
        self
    }

    /// Keeps `claim` until `stop`, or the end of a cancelled launch, has ended the driver.
    #[must_use]
    pub fn claiming(mut self, claim: Arc<dyn DeviceClaim>) -> Self {
        self.claim = Mutex::new(Some(claim));
        self
    }

    #[must_use]
    pub fn with_runner(mut self, runner: impl ProcessRunning + 'static) -> Self {
        self.runner = Arc::new(runner);
        self
    }

    #[must_use]
    pub fn with_timing(mut self, start_timeout: Duration, poll_interval: Duration) -> Self {
        self.start_timeout = start_timeout;
        self.poll_interval = poll_interval;
        self
    }

    pub fn state(&self) -> DriverProcessState {
        self.shared().state
    }

    /// The running driver's client; `None` unless `state` is `Ready`.
    pub fn client(&self) -> Option<DriverClient> {
        self.shared().client.clone()
    }

    /// Where the running driver answers; `None` unless `state` is `Ready`.
    pub fn address(&self) -> Option<DriverAddress> {
        self.shared().address.clone()
    }

    /// What the driver answered to `health` when it became ready (including its
    /// `supported_commands`); `None` unless `state` is `Ready`.
    pub fn health(&self) -> Option<HealthInfo> {
        self.shared().health.clone()
    }

    fn claim(&self) -> MutexGuard<'_, Option<Arc<dyn DeviceClaim>>> {
        self.claim
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
    }

    fn shared(&self) -> MutexGuard<'_, Shared> {
        self.shared
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
    }

    /// Starts the driver (or joins a start in progress) and returns its client once `health`
    /// answers with this host's protocol version; returns the current one when already ready.
    /// `None` when `stop` cancelled the start.
    ///
    /// `DRIVER_START_FAILED` when the process exits early or isn't healthy within
    /// `start_timeout` (the hint has the log path and tail); `DRIVER_PROTOCOL_MISMATCH` for
    /// another protocol version.
    pub async fn start(&self) -> Result<Option<DriverClient>, CrampetError> {
        let launches = {
            let shared = self.shared();
            if let (DriverProcessState::Ready, Some(client)) = (shared.state, &shared.client) {
                return Ok(Some(client.clone()));
            }
            shared.launches
        };
        let _starting = self.starting.lock().await;
        {
            let shared = self.shared();
            if let (DriverProcessState::Ready, Some(client)) = (shared.state, &shared.client) {
                return Ok(Some(client.clone()));
            }
            if shared.launches != launches
                && let Some(failure) = &shared.last_failure
            {
                return match failure {
                    Unstarted::Cancelled => Ok(None),
                    Unstarted::Failed(error) => Err(error.clone()),
                };
            }
        }
        let result = self.launch().await;
        let mut shared = self.shared();
        shared.launches += 1;
        shared.last_failure = match &result {
            Ok(Some(_)) => None,
            Ok(None) => Some(Unstarted::Cancelled),
            Err(error) => Some(Unstarted::Failed(error.clone())),
        };
        result
    }

    /// Asks the driver to shut down (`/v1/shutdown`), then escalates SIGINT → SIGTERM → SIGKILL
    /// if the process is still alive. Cancels a start in progress. Always ends in `Stopped`, with
    /// the device free for others.
    pub async fn stop(&self) {
        if let Some(claim) = self.claim().as_ref() {
            claim.ending();
        }
        self.stop_child().await;
        self.claim().take();
    }

    async fn stop_child(&self) {
        self.cancel.send_modify(|count| *count += 1);
        let _starting = self.starting.lock().await;
        let (child, client) = {
            let mut shared = self.shared();
            shared.state = DriverProcessState::Stopped;
            shared.health = None;
            shared.address = None;
            (shared.child.take(), shared.client.take())
        };
        let Some(child) = child.filter(|child| child.is_running()) else {
            return;
        };
        if let Some(client) = client {
            let asked = client
                .send(
                    ShutdownCommand,
                    EmptyPayload {},
                    Some(Duration::from_secs(5)),
                )
                .await;
            // One that can't be asked won't end on its own.
            if asked.is_ok()
                && child
                    .wait_for_exit_timeout(Duration::from_secs(15))
                    .await
                    .is_some()
            {
                return;
            }
        }
        // SIGINT lets xcodebuild wind the test run down.
        child.stop_escalating(StopGrace::default()).await;
    }

    /// Whether the driver is up and answers `health` within 2 s.
    pub async fn answers(&self) -> bool {
        let Some(client) = self.client() else {
            return false;
        };
        client
            .send(HealthCommand, EmptyPayload {}, Some(HEALTH_TIMEOUT))
            .await
            .is_ok()
    }

    /// Writes the running driver's output to this log instead, also hiding these secrets; for
    /// `None`, drops it and lets go of them.
    pub fn log_to(&self, log: Option<(&Path, &SecretRedaction)>) -> Result<(), CrampetError> {
        let child = self.shared().child.clone().ok_or_else(|| {
            CrampetError::new(Code::DriverUnavailable, "The driver isn't running")
        })?;
        match log {
            Some((path, redaction)) => {
                create_parent(path)?;
                child.redirect_output(Some(path), &as_logged(redaction))
            }
            None => child.redirect_output(None, &SecretRedaction::none()),
        }
    }

    /// `stop` then `start`, holding on to the device in between.
    pub async fn restart(&self) -> Result<Option<DriverClient>, CrampetError> {
        tracing::debug!(device = %self.device, "driver restarting");
        self.stop_child().await;
        self.start().await
    }

    // Launching

    async fn launch(&self) -> Result<Option<DriverClient>, CrampetError> {
        let mut cancelled = self.cancel.subscribe();
        let generation = {
            let mut shared = self.shared();
            shared.generation += 1;
            shared.state = DriverProcessState::Starting;
            shared.client = None;
            shared.health = None;
            shared.generation
        };

        let started = Instant::now();
        let port = free_loopback_port()?;
        let token = random_token();
        let command = self.serve_command(port, &token);
        create_parent(&self.log)?;
        let child: Arc<dyn RunningProcess> = Arc::from(self.runner.start(
            &command,
            Some(&self.log),
            &as_logged(&self.redaction),
        )?);
        self.shared().child = Some(child.clone());
        watch_exit(Arc::downgrade(&self.shared), child.clone(), generation);
        // A dropped `start` can't await the cleanup below: the guard stops the child instead.
        let mut abandoned = Abandoned(Some(Launch {
            child: child.clone(),
            shared: self.shared.clone(),
            claim: self.claim().clone(),
        }));

        let client = DriverClient::on_port(port, Some(token.clone()));
        let result = self
            .wait_until_healthy(&client, child.as_ref(), &mut cancelled)
            .await
            .and_then(|health| match health {
                Some(health) if health.protocol_version != commands::VERSION => {
                    Err(CrampetError::new(
                        Code::DriverProtocolMismatch,
                        format!(
                            "The driver speaks protocol v{}; this host needs v{}",
                            health.protocol_version,
                            commands::VERSION
                        ),
                    )
                    .with_hint("Rebuild CrampetDriver from the same sources as this Crampet."))
                }
                health => Ok(health),
            });
        abandoned.0 = None;
        match result {
            Ok(Some(health)) => {
                let mut shared = self.shared();
                shared.state = DriverProcessState::Ready;
                shared.client = Some(client.clone());
                shared.address = Some(DriverAddress {
                    port,
                    token: Secret::new(token),
                });
                shared.health = Some(health);
                let elapsed_ms = elapsed_ms(started);
                tracing::info!(port, elapsed_ms, "driver started and answering");
                Ok(Some(client))
            }
            failed => {
                if child.is_running() {
                    self.shared().state = DriverProcessState::Stopped;
                    child.stop_escalating(StopGrace::default()).await;
                } else {
                    // What the exit watcher records, now, so the caller sees it on return.
                    let code = child.wait_for_exit().await;
                    let mut shared = self.shared();
                    if shared.generation == generation
                        && shared.state != DriverProcessState::Stopped
                    {
                        shared.state = DriverProcessState::Exited(code);
                    }
                }
                let mut shared = self.shared();
                if shared.generation == generation {
                    shared.child = None;
                }
                failed.map(|_| None)
            }
        }
    }

    fn serve_command(&self, port: u16, token: &str) -> ProcessCommand {
        xcodebuild_command(
            [
                "test-without-building",
                "-xctestrun",
                &self.xctestrun.to_string_lossy(),
                "-destination",
                &format!("id={}", self.device),
                SERVE_TEST,
            ]
            .map(str::to_owned),
            BTreeMap::from([
                (
                    format!("TEST_RUNNER_{}", environment::PORT),
                    port.to_string(),
                ),
                (
                    format!("TEST_RUNNER_{}", environment::TOKEN),
                    token.to_owned(),
                ),
            ]),
        )
    }

    async fn wait_until_healthy(
        &self,
        client: &DriverClient,
        child: &dyn RunningProcess,
        cancelled: &mut watch::Receiver<u64>,
    ) -> Result<Option<HealthInfo>, CrampetError> {
        let deadline = tokio::time::Instant::now() + self.start_timeout;
        // Polled every `poll_interval` while the driver starts: one line at the end, not one a poll.
        let mut attempts = 0_u32;
        loop {
            attempts += 1;
            if cancelled.has_changed().unwrap_or(true) {
                return Ok(None);
            }
            if !child.is_running() {
                let code = child.wait_for_exit().await;
                return Err(CrampetError::new(
                    Code::DriverStartFailed,
                    format!("The driver exited with status {code} before it became healthy"),
                )
                .with_hint(self.log_hint()));
            }
            let last_error = match client
                .send(HealthCommand, EmptyPayload {}, Some(HEALTH_TIMEOUT))
                .await
            {
                Ok(health) => {
                    tracing::debug!(attempts, "driver answered its health check");
                    return Ok(Some(health));
                }
                Err(error) if error.code == Code::DriverProtocolMismatch => return Err(error),
                Err(error) => error,
            };
            if tokio::time::Instant::now() >= deadline {
                tracing::debug!(attempts, error_code = %last_error.code, "driver never answered");
                return Err(CrampetError::new(
                    Code::DriverStartFailed,
                    format!(
                        "The driver didn't become healthy within {} (last error: {})",
                        swift_duration(self.start_timeout),
                        last_error.message
                    ),
                )
                .with_hint(self.log_hint()));
            }
            tokio::select! {
                () = tokio::time::sleep(self.poll_interval) => {}
                _ = cancelled.changed() => return Ok(None),
            }
        }
    }

    fn log_hint(&self) -> String {
        log_hint(&self.log)
    }
}

/// `XCTest` logs typed text as `Type '<its first 18 characters>...'`, which whole values miss.
fn as_logged(redaction: &SecretRedaction) -> SecretRedaction {
    redaction.matching_truncations(18, "...")
}

#[track_caller]
fn create_parent(log: &Path) -> Result<(), CrampetError> {
    let Some(folder) = log.parent() else {
        return Ok(());
    };
    match std::fs::create_dir_all(folder) {
        Ok(()) => Ok(()),
        Err(error) => Err(CrampetError::new(
            Code::Internal,
            format!("Can't create {}: {error}", folder.display()),
        )
        .with_source(error)),
    }
}

/// Watches for the child's exit for as long as it lives, past the launch that started it: a
/// task of its own, as the driver outlives every call on `DriverProcess`.
fn watch_exit(shared: Weak<Mutex<Shared>>, child: Arc<dyn RunningProcess>, generation: u64) {
    tokio::spawn(async move {
        let code = child.wait_for_exit().await;
        let Some(shared) = shared.upgrade() else {
            return;
        };
        let mut shared = shared
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        if shared.generation != generation {
            return;
        }
        shared.child = None;
        shared.client = None;
        shared.address = None;
        shared.health = None;
        if shared.state != DriverProcessState::Stopped {
            tracing::debug!(exit_code = code, "driver exited on its own");
            shared.state = DriverProcessState::Exited(code);
        }
    });
}

/// Stops the child of a launch whose `start` was dropped before it ended, as Swift's cancelled
/// start does; disarmed by setting it to `None`.
struct Abandoned(Option<Launch>);

struct Launch {
    child: Arc<dyn RunningProcess>,
    shared: Arc<Mutex<Shared>>,
    claim: Option<Arc<dyn DeviceClaim>>,
}

impl Drop for Abandoned {
    fn drop(&mut self) {
        let Some(Launch {
            child,
            shared,
            claim,
        }) = self.0.take()
        else {
            return;
        };
        if let Some(claim) = &claim {
            claim.ending();
        }
        if let Ok(mut shared) = shared.lock() {
            shared.state = DriverProcessState::Stopped;
            shared.child = None;
        }
        // A task of its own: a drop can't await the stop.
        if let Ok(runtime) = tokio::runtime::Handle::try_current() {
            runtime.spawn(async move {
                child.stop_escalating(StopGrace::default()).await;
                drop(claim);
            });
        } else {
            child.kill();
        }
    }
}

/// The log's path and its last 15 lines, for a failed start's hint.
pub(crate) fn log_hint(log: &Path) -> String {
    let data = std::fs::read(log).unwrap_or_default();
    let tail = String::from_utf8_lossy(&data[data.len().saturating_sub(4000)..]).into_owned();
    let lines: Vec<&str> = tail
        .split([
            '\n', '\r', '\u{0B}', '\u{0C}', '\u{85}', '\u{2028}', '\u{2029}',
        ])
        .filter(|line| !line.is_empty())
        .collect();
    let last = lines[lines.len().saturating_sub(15)..].join("\n");
    if last.is_empty() {
        format!("Driver log: {}", log.display())
    } else {
        format!("Driver log: {}\n{last}", log.display())
    }
}

/// Four random 64-bit numbers in hex, as Swift spells them (no leading zeros).
pub(crate) fn random_token() -> String {
    let bytes: Vec<u8> = [uuid::Uuid::new_v4(), uuid::Uuid::new_v4()]
        .iter()
        .flat_map(|uuid| *uuid.as_bytes())
        .collect();
    let (words, _) = bytes.as_chunks::<8>();
    words.iter().fold(String::new(), |mut token, word| {
        let _ = write!(token, "{:x}", u64::from_le_bytes(*word));
        token
    })
}

/// Asks the kernel for an ephemeral port on 127.0.0.1 by binding port 0, then releases it.
/// Another process could take it in between; the driver start then fails and can be retried.
pub(crate) fn free_loopback_port() -> Result<u16, CrampetError> {
    TcpListener::bind((Ipv4Addr::LOCALHOST, 0))
        .and_then(|listener| listener.local_addr())
        .map(|address| address.port())
        .map_err(|error| {
            CrampetError::new(
                Code::Internal,
                format!("Can't find a free loopback port: {error}"),
            )
        })
}
