//! A command's side: finding the service, or starting it, and driving through a lease.

use std::collections::BTreeMap;
use std::fmt;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use async_trait::async_trait;
use crampet_device::{
    DeviceClaim, DeviceId, DeviceLocale, DriverAddress, DriverLauncher, LaunchedDriver, UiDriver,
};
use crampet_primitives::error::Code;
use crampet_primitives::{CrampetError, Platform, Secret, SecretRedaction};
use crampet_processes::{ProcessCommand, start_detached};
use tokio::sync::Mutex;
use tokio::time::{Instant, timeout};

use super::files::Files;
use super::protocol::{Channel, Greeting, Hello, Reply, Request, Wants};
use super::{BackgroundStatus, identity};
use crate::EngineConfiguration;

/// How long to wait for a service that was just started, or for one that's ending to make room:
/// it stops an idle driver in ~1.5 s. After that the command does without.
const START_WAIT: Duration = Duration::from_secs(5);

/// It answers at once: what takes longer isn't the service.
const WELCOME_WAIT: Duration = Duration::from_secs(2);

/// The service lets a driver take ~30 s to stop.
const STOP_WAIT: Duration = Duration::from_secs(40);

/// What the service gets of this process's environment: what Xcode's tools need, and never a
/// secret, as it outlives the command.
const INHERITED: [&str; 11] = [
    "DEVELOPER_DIR",
    "HOME",
    "LANG",
    "LC_ALL",
    "LOGNAME",
    "PATH",
    "SHELL",
    "SYSTEMROOT",
    "TEMP",
    "TMPDIR",
    "USER",
];

/// The service, for the sessions that keep their driver in it.
pub(crate) struct Background {
    executable: PathBuf,
    configuration: EngineConfiguration,
    has_started: AtomicBool,
}

impl Background {
    /// `None` when the engine wasn't given a `crampet` to start one with.
    pub(crate) fn new(configuration: &EngineConfiguration) -> Option<Self> {
        Some(Self {
            executable: configuration.background.clone()?,
            configuration: configuration.clone(),
            has_started: AtomicBool::new(false),
        })
    }

    pub(super) fn has_started(&self) -> bool {
        self.has_started.load(Ordering::Relaxed)
    }

    /// The service's claim on `device`; `None` when it has none to give, and the session claims
    /// the device and keeps its driver itself.
    pub(crate) async fn lease(
        &self,
        platform: Platform,
        device: &DeviceId,
        locale: &DeviceLocale,
    ) -> Option<Lease> {
        let deadline = Instant::now() + START_WAIT;
        let mut is_asked = false;
        loop {
            let wants = Wants::Lease {
                identity: identity(&self.executable, &self.configuration),
                platform,
                device: device.clone(),
                locale: locale.clone(),
            };
            match greet(&self.configuration, wants).await {
                Some((channel, Greeting::Leased)) => {
                    return Some(Lease(Arc::new(Mutex::new(Some(channel)))));
                }
                Some((_, Greeting::Refused | Greeting::Leaving { is_in_use: true })) => {
                    tracing::debug!(%device, "the background service can't take the device");
                    return None;
                }
                _ => {}
            }
            if !is_asked {
                is_asked = true;
                if let Err(error) = self.start() {
                    tracing::warn!("couldn't start the background service: {error:#}");
                    return None;
                }
            }
            if Instant::now() >= deadline {
                tracing::warn!("the background service didn't start");
                return None;
            }
            tokio::time::sleep(Duration::from_millis(25)).await;
        }
    }

    fn start(&self) -> Result<(), CrampetError> {
        let mut environment: BTreeMap<String, String> = INHERITED
            .iter()
            .filter_map(|&name| {
                let value = self.configuration.environment.get(name)?;
                Some((name.to_owned(), value.clone()))
            })
            .collect();
        let store = self.configuration.store.to_string_lossy().into_owned();
        environment.insert("CRAMPET_STORE".to_owned(), store);
        environment.insert("CRAMPET_LOG".to_owned(), "info".to_owned());
        let files = Files::new(&self.configuration);
        files.create()?;
        start_detached(
            &ProcessCommand {
                environment,
                inherits_environment: false,
                // Not the command's, which it would keep from being deleted or unmounted.
                current_directory: Some(self.configuration.store.clone()),
                ..ProcessCommand::new(&self.executable, ["background", "serve"])
            },
            &files.log(),
        )?;
        self.has_started.store(true, Ordering::Relaxed);
        Ok(())
    }
}

pub(super) async fn status(configuration: &EngineConfiguration) -> Option<BackgroundStatus> {
    match greet(configuration, Wants::Status).await? {
        (_, Greeting::Status(status)) => Some(status),
        _ => None,
    }
}

pub(super) async fn stop(configuration: &EngineConfiguration) -> Option<BackgroundStatus> {
    match greet(configuration, Wants::Stop).await? {
        (_, Greeting::Status(status)) => Some(status),
        _ => None,
    }
}

/// Connects and says what for; `None` when no service answers.
async fn greet(configuration: &EngineConfiguration, wants: Wants) -> Option<(Channel, Greeting)> {
    let address = Files::new(configuration).address()?;
    let mut channel = Channel::connect(address.port).await.ok()?;
    let hello = Hello {
        token: address.token,
        wants,
    };
    channel.send(&hello).await.ok()?;
    let welcome = timeout(WELCOME_WAIT, channel.receive::<Greeting>()).await;
    // A killed service's port can be anyone's by now, and a lease sends secrets.
    match welcome {
        Ok(Ok(Some(Greeting::Welcome { proof }))) if proof == address.proof => {}
        _ => return None,
    }
    // Claiming a device waits for whoever is letting go of it, as a boot would.
    let greeting = channel.receive().await.ok()??;
    Some((channel, greeting))
}

/// The device, held by the service for as long as this connection is open. Whatever ends the
/// command closes it, and the service then stops the driver.
#[derive(Clone)]
pub(crate) struct Lease(Arc<Mutex<Option<Channel>>>);

impl fmt::Debug for Lease {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("Lease")
    }
}

/// Dropped with the last copy of the lease; the service tells others how the device is used.
impl DeviceClaim for Lease {}

impl Lease {
    pub(crate) fn claim(&self) -> Arc<dyn DeviceClaim> {
        Arc::new(self.clone())
    }

    /// `DriverLauncher::start`, or the kept driver, in the service.
    pub(crate) async fn start(
        &self,
        drivers: &dyn DriverLauncher,
        products: &Path,
        log: &Path,
        redaction: &SecretRedaction,
    ) -> Result<Arc<dyn LaunchedDriver>, CrampetError> {
        let request = Request::Start {
            products: products.to_owned(),
            log: log.to_owned(),
            secrets: redaction
                .exposed()
                .map(|(value, shown)| (value.to_owned(), shown.to_owned()))
                .collect(),
        };
        let address = match self.ask(&request).await? {
            Reply::Started { port, token } => DriverAddress {
                port,
                token: Secret::new(token),
            },
            Reply::Failed(error) => return Err(error),
            Reply::Exited(_) | Reply::Answers(_) | Reply::Done => return Err(gone(None)),
        };
        Ok(Arc::new(LeasedDriver {
            lease: self.clone(),
            ui: drivers.connect(&address),
            address,
        }))
    }

    /// Lets go of the device, the driver kept if it `served` a session to its end, or none.
    pub(crate) async fn release(&self, served: bool) {
        // A request dropped halfway has closed the connection, which released the device.
        if self.0.lock().await.is_none() {
            return;
        }
        if let Err(error) = self.ask(&Request::Release { served }).await {
            tracing::warn!("couldn't leave the driver running: {error:#}");
        }
        self.0.lock().await.take();
    }

    /// Dropped halfway, or failing, it closes the connection: the answers would no longer match.
    async fn ask(&self, request: &Request) -> Result<Reply, CrampetError> {
        let mut slot = self.0.lock().await;
        let mut channel = slot.take().ok_or_else(|| gone(None))?;
        channel
            .send(request)
            .await
            .map_err(|error| gone(Some(error)))?;
        let reply = channel
            .receive()
            .await
            .map_err(|error| gone(Some(error)))?
            .ok_or_else(|| gone(None))?;
        *slot = Some(channel);
        Ok(reply)
    }
}

#[track_caller]
fn gone(error: Option<io::Error>) -> CrampetError {
    let gone = CrampetError::new(
        Code::DriverUnavailable,
        "The background service that runs the driver ended",
    )
    .with_hint("Run again: a new one starts by itself");
    match error {
        Some(error) => gone.with_source(error),
        None => gone,
    }
}

/// The driver a lease started, which the service watches, logs and stops.
struct LeasedDriver {
    lease: Lease,
    ui: Arc<dyn UiDriver>,
    address: DriverAddress,
}

#[async_trait]
impl LaunchedDriver for LeasedDriver {
    fn ui(&self) -> Arc<dyn UiDriver> {
        Arc::clone(&self.ui)
    }

    fn address(&self) -> Option<DriverAddress> {
        Some(self.address.clone())
    }

    async fn has_exited(&self) -> bool {
        !matches!(
            self.lease.ask(&Request::HasExited).await,
            Ok(Reply::Exited(false))
        )
    }

    async fn answers(&self) -> bool {
        matches!(
            self.lease.ask(&Request::Answers).await,
            Ok(Reply::Answers(true))
        )
    }

    fn log_to(&self, _: Option<(&Path, &SecretRedaction)>) -> Result<(), CrampetError> {
        Err(CrampetError::new(
            Code::Unsupported,
            "The background service writes this driver's log",
        ))
    }

    async fn stop(&self) {
        // Nothing to do when it fails: the closed connection stops the driver too.
        let _ = timeout(STOP_WAIT, self.lease.ask(&Request::Stop)).await;
    }
}
