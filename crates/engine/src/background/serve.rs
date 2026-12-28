//! The service's side.

use std::net::Ipv4Addr;
use std::path::Path;
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Duration;

use crampet_device::{DeviceId, DeviceLocale};
use crampet_primitives::error::Code;
use crampet_primitives::{CrampetError, Platform, SecretRedaction};
use tokio::net::{TcpListener, TcpStream};
use tokio::task::JoinSet;
use tokio::time::{Instant, timeout};
use tokio_util::sync::CancellationToken;
use uuid::Uuid;

use super::files::{Address, Files};
use super::protocol::{Channel, Greeting, Hello, Reply, Request, Wants};
use super::{BackgroundStatus, identity};
use crate::Engine;
use crate::kept_drivers::{Handover, Keeper, StopOnDrop};

/// How long it stays with nothing to keep: time for the command that started it to connect, or for
/// the next one after a driver that wasn't kept.
const QUIET_LIMIT: Duration = Duration::from_secs(10);

/// How long one that is ending may take to stop its drivers, before this one gives way.
const LOCK_WAIT: Duration = Duration::from_secs(5);

const LOOK: Duration = Duration::from_millis(200);

pub(super) async fn serve(
    engine: &Engine,
    ended: impl Future<Output = ()>,
) -> Result<(), CrampetError> {
    let files = Files::new(engine.configuration());
    let Some(_lock) = files.lock(LOCK_WAIT).await? else {
        return Ok(());
    };
    files.clear_log();
    let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0))
        .await
        .map_err(cant_listen)?;
    let port = listener.local_addr().map_err(cant_listen)?.port();
    let executable = engine.configuration().background.clone();
    let service = Arc::new(Service {
        token: unguessable(),
        proof: unguessable(),
        identity: identity(&executable.unwrap_or_default(), engine.configuration()),
        engine: engine.clone(),
        leases: AtomicUsize::new(0),
        leaving: CancellationToken::new(),
    });
    files.publish(&Address {
        port,
        token: service.token.clone(),
        proof: service.proof.clone(),
    })?;
    tracing::info!(port, "background service started");

    let mut connections = JoinSet::new();
    let mut busy_at = Instant::now();
    tokio::pin!(ended);
    loop {
        tokio::select! {
            accepted = listener.accept() => match accepted {
                Ok((stream, _)) => {
                    connections.spawn(Arc::clone(&service).answer(stream));
                }
                // Out of descriptors, most likely: not one more turn at once.
                Err(_) => tokio::time::sleep(LOOK).await,
            },
            Some(_) = connections.join_next() => {}
            () = tokio::time::sleep(LOOK) => {}
            () = &mut ended => break,
        }
        let is_leaving = service.leaving.is_cancelled();
        if !connections.is_empty() || (!is_leaving && !engine.kept_drivers().is_empty()) {
            busy_at = Instant::now();
        } else if is_leaving || busy_at.elapsed() >= QUIET_LIMIT {
            break;
        }
    }

    // First, so the next command starts another service, which waits for the lock.
    files.withdraw();
    drop(listener);
    connections.shutdown().await;
    engine.kept_drivers().let_go(None);
    engine.kept_drivers().stopped().await;
    tracing::info!("background service ended");
    Ok(())
}

fn unguessable() -> String {
    format!("{}{}", Uuid::new_v4().simple(), Uuid::new_v4().simple())
}

#[track_caller]
fn cant_listen(error: std::io::Error) -> CrampetError {
    CrampetError::new(
        Code::Internal,
        format!("The background service can't listen: {error}"),
    )
    .with_source(error)
}

struct Service {
    engine: Engine,
    token: String,
    proof: String,
    identity: String,
    leases: AtomicUsize,
    leaving: CancellationToken,
}

/// Counts a lease for as long as it lives, a task that's aborted included.
struct Counted<'a>(&'a AtomicUsize);

impl<'a> Counted<'a> {
    fn new(leases: &'a AtomicUsize) -> Self {
        leases.fetch_add(1, Ordering::SeqCst);
        Self(leases)
    }
}

impl Drop for Counted<'_> {
    fn drop(&mut self) {
        self.0.fetch_sub(1, Ordering::SeqCst);
    }
}

impl Service {
    async fn answer(self: Arc<Self>, stream: TcpStream) {
        let mut channel = Channel::new(stream);
        let hello = timeout(Duration::from_secs(5), channel.receive::<Hello>()).await;
        let Ok(Ok(Some(Hello { token, wants }))) = hello else {
            return;
        };
        if token != self.token {
            return;
        }
        let proof = self.proof.clone();
        if channel.send(&Greeting::Welcome { proof }).await.is_err() {
            return;
        }
        match wants {
            Wants::Status => {
                let _ = channel.send(&Greeting::Status(self.status())).await;
            }
            Wants::Stop => {
                let status = self.status();
                self.leave();
                let _ = channel.send(&Greeting::Status(status)).await;
            }
            Wants::Lease {
                identity,
                platform,
                device,
                locale,
            } => {
                if identity != self.identity {
                    self.leave();
                }
                if self.leaving.is_cancelled() {
                    let is_in_use = self.leases.load(Ordering::SeqCst) > 0;
                    let _ = channel.send(&Greeting::Leaving { is_in_use }).await;
                    return;
                }
                let _counted = Counted::new(&self.leases);
                let result = self.lease(channel, platform, &device, &locale).await;
                if let Err(error) = result {
                    tracing::warn!(%device, "a command's lease ended: {error:#}");
                }
            }
        }
    }

    fn status(&self) -> BackgroundStatus {
        BackgroundStatus {
            pid: std::process::id(),
            in_use: self.leases.load(Ordering::SeqCst),
            kept: self.engine.kept_drivers().list(),
        }
    }

    /// Takes no more commands, and keeps no driver of those it has.
    fn leave(&self) {
        self.leaving.cancel();
        self.engine.kept_drivers().let_go(None);
    }

    /// Serves one command until it releases the device or its connection closes. A driver it
    /// still has then is stopped, as whatever the command was doing is cut short.
    async fn lease(
        &self,
        mut channel: Channel,
        platform: Platform,
        device: &DeviceId,
        locale: &DeviceLocale,
    ) -> Result<(), CrampetError> {
        let adapters = self.engine.adapters().on(platform)?;
        let kept = self.engine.kept_drivers();
        let keeper = kept.keeper(Path::new(""));
        let handover = Handover::new(kept, Some(&keeper), locale);
        let claim = match handover.take_kept(device).await {
            Some(claim) => claim,
            None => match adapters.devices.claim(device).await {
                Ok(claim) => claim,
                Err(error) => {
                    let _ = channel.send(&Greeting::Refused).await;
                    return Err(error);
                }
            },
        };
        if channel.send(&Greeting::Leased).await.is_err() {
            return Ok(());
        }
        let mut driver: Option<StopOnDrop> = None;
        while let Ok(Some(request)) = channel.receive::<Request>().await {
            let reply = match request {
                Request::Start {
                    products,
                    log,
                    secrets,
                } => {
                    let redaction = SecretRedaction::from_exposed(secrets);
                    let start = handover.start(
                        adapters.drivers.as_ref(),
                        &products,
                        device,
                        &claim,
                        &log,
                        &redaction,
                    );
                    let started = tokio::select! {
                        started = start => started,
                        // It says nothing before the answer: the command was cancelled.
                        _ = channel.receive::<Request>() => break,
                    };
                    match started {
                        Ok(started) => started_reply(driver.insert(started)),
                        Err(error) => Reply::Failed(error),
                    }
                }
                Request::HasExited => Reply::Exited(match &driver {
                    Some(driver) => driver.driver().running.has_exited().await,
                    None => true,
                }),
                Request::Answers => Reply::Answers(match &driver {
                    Some(driver) => driver.driver().running.answers().await,
                    None => false,
                }),
                Request::Stop => {
                    if let Some(driver) = driver.take() {
                        driver.stop().await;
                    }
                    Reply::Done
                }
                Request::Release { served } => {
                    release(&handover, &keeper, driver.take(), served).await;
                    let _ = channel.send(&Reply::Done).await;
                    return Ok(());
                }
            };
            if channel.send(&reply).await.is_err() {
                break;
            }
        }
        tracing::info!(%device, "a command ended without releasing the device");
        Ok(())
    }
}

fn started_reply(started: &StopOnDrop) -> Reply {
    match started.driver().running.address() {
        Some(address) => Reply::Started {
            port: address.port,
            token: address.token.into_exposed(),
        },
        None => Reply::Failed(CrampetError::new(
            Code::DriverUnavailable,
            "The driver exited as soon as it had started",
        )),
    }
}

async fn release(
    handover: &Handover<'_>,
    keeper: &Keeper,
    driver: Option<StopOnDrop>,
    served: bool,
) {
    match driver {
        Some(driver) if served => handover.keep(driver, keeper).await,
        driver => handover.give_back(driver).await,
    }
}
