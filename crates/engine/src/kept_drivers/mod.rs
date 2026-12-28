//! Drivers that outlive the run that started them, for the next one on their device (ADR-0019).
//! Nothing here outlives the engine: whoever keeps drivers ends with `Engine::shutdown`. The background
//! service (ADR-0020) is an engine that only does this.

mod seen_secrets;

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError, Weak};
use std::time::Duration;

use async_trait::async_trait;
use crampet_device::{
    DeviceClaim, DeviceId, DeviceLocale, DriverLauncher, HeldDevices, LaunchedDriver,
};
use crampet_primitives::{CrampetError, Platform, SecretRedaction};
use tokio::runtime::Handle;
use tokio::task::JoinHandle;
use tokio::time::Instant;
use tokio_util::sync::CancellationToken;
use tokio_util::task::TaskTracker;

use crate::background::{Background, KeptDriver, Lease};
use seen_secrets::SeenSecrets;

/// For whom a driver is kept: one per project, cancelled when its drivers are to go, those its
/// runs under way would leave included.
pub(crate) type Keeper = CancellationToken;

/// A running driver, and what decides whether another run can use it.
#[derive(Clone)]
pub(crate) struct ReusableDriver {
    pub(crate) running: Arc<dyn LaunchedDriver>,
    pub(crate) claim: Arc<dyn DeviceClaim>,
    pub(crate) device: DeviceId,
    /// The device's when it started: setting another reboots the device, which ends it.
    pub(crate) locale: DeviceLocale,
    /// What it was launched from, whose path names its sources' hash.
    pub(crate) products: PathBuf,
    /// How many times it has been kept.
    pub(crate) uses: u32,
    seen: SeenSecrets,
    /// Set when it runs in the background service, which keeps it.
    pub(crate) lease: Option<Lease>,
}

/// A driver stopped if this is dropped holding it: a cancelled preparation can't await.
pub(crate) struct StopOnDrop {
    driver: Option<ReusableDriver>,
    stopping: TaskTracker,
}

impl StopOnDrop {
    pub(crate) fn driver(&self) -> &ReusableDriver {
        self.driver.as_ref().expect("held until it's consumed")
    }

    pub(crate) fn release(mut self) -> ReusableDriver {
        self.driver.take().expect("held until it's consumed")
    }

    pub(crate) async fn stop(mut self) {
        if let Some(stopping) = self.begin_stop() {
            let _ = stopping.await;
        }
    }

    /// In a task of its own: a drop can't await the stop, and a cancel mustn't cut one short.
    /// `KeptDrivers::stopped` waits for it.
    fn begin_stop(&mut self) -> Option<JoinHandle<()>> {
        let runtime = Handle::try_current().ok()?;
        let driver = self.driver.take()?;
        driver.claim.ending();
        let stop = async move { driver.running.stop().await };
        Some(self.stopping.spawn_on(stop, &runtime))
    }
}

impl Drop for StopOnDrop {
    fn drop(&mut self) {
        self.begin_stop();
    }
}

/// The idle drivers, one per device at most. Each holds its device's claim.
#[derive(Clone)]
pub(crate) struct KeptDrivers(Arc<Shared>);

struct Shared {
    state: Mutex<State>,
    /// The stops in progress. Always closed, so that waiting for them ends.
    stopping: TaskTracker,
}

#[derive(Default)]
struct State {
    idle: HashMap<DeviceId, Idle>,
    /// By the project's folder.
    keepers: HashMap<PathBuf, Keeper>,
    kept: u64,
}

struct Idle {
    driver: StopOnDrop,
    keeper: Keeper,
    /// Tells this stay from the driver's earlier ones, which may still be watched.
    stay: u64,
    expires: Instant,
}

impl Shared {
    fn state(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

impl Default for KeptDrivers {
    fn default() -> Self {
        let stopping = TaskTracker::new();
        stopping.close();
        Self(Arc::new(Shared {
            state: Mutex::default(),
            stopping,
        }))
    }
}

impl KeptDrivers {
    /// Working assumptions (ADR-0019): an idle driver holds a few hundred MB, and one that served
    /// many runs may have slowed down.
    const IDLE_LIMIT: Duration = Duration::from_mins(10);
    const MAX_USES: u32 = 50;
    /// How often to look for another process that wants an idle driver's device.
    const LOOK: Duration = Duration::from_millis(500);

    pub(crate) fn keeper(&self, project: &Path) -> Keeper {
        let mut state = self.0.state();
        let keeper = state.keepers.entry(project.to_owned()).or_default();
        keeper.clone()
    }

    pub(crate) fn guard(&self, driver: ReusableDriver) -> StopOnDrop {
        StopOnDrop {
            driver: Some(driver),
            stopping: self.0.stopping.clone(),
        }
    }

    /// Stops `old`, which no longer serves, and starts another like it on the same claim, in
    /// the background service when `old` ran there (D86).
    pub(crate) async fn replace(
        &self,
        old: StopOnDrop,
        drivers: &dyn DriverLauncher,
        log: &Path,
        redaction: &SecretRedaction,
    ) -> Result<ReusableDriver, CrampetError> {
        let ReusableDriver {
            claim,
            device,
            locale,
            products,
            lease,
            ..
        } = old.driver().clone();
        let handover = Handover::new(self, None, &locale).with_lease(lease);
        old.stop().await;
        let new = handover
            .start(drivers, &products, &device, &claim, log, redaction)
            .await?;
        Ok(new.release())
    }

    /// Keeps `driver`, which has just served a run, for the next one on its device, or stops it
    /// when it's worn out or gone, or `keeper` is.
    pub(crate) async fn keep(&self, mut driver: ReusableDriver, keeper: &Keeper) {
        driver.uses += 1;
        self.rest(driver, keeper).await;
    }

    async fn rest(&self, driver: ReusableDriver, keeper: &Keeper) {
        let (uses, device) = (driver.uses, driver.device.clone());
        let is_fit = uses < Self::MAX_USES
            && !keeper.is_cancelled()
            && !driver.running.has_exited().await
            && driver.running.log_to(None).is_ok();
        let driver = self.guard(driver);
        let stay = {
            let mut state = self.0.state();
            // Again, under the lock `let_go` cancels it in.
            if is_fit && !keeper.is_cancelled() {
                state.kept += 1;
                let stay = state.kept;
                driver.driver().claim.idle();
                let idle = Idle {
                    driver,
                    keeper: keeper.clone(),
                    stay,
                    expires: Instant::now() + Self::IDLE_LIMIT,
                };
                state.idle.insert(device.clone(), idle);
                Ok(stay)
            } else {
                Err(driver)
            }
        };
        let stay = match stay {
            Ok(stay) => stay,
            Err(driver) => {
                tracing::debug!(%device, uses, "driver not kept");
                driver.stop().await;
                return;
            }
        };
        tracing::debug!(%device, uses, "driver kept for the next run");
        let shared = Arc::downgrade(&self.0);
        // A task of its own: nothing awaits an idle driver. It holds the drivers only weakly.
        tokio::spawn(async move {
            while goes_on(&shared, &device, stay) {
                tokio::time::sleep(Self::LOOK).await;
            }
        });
    }

    fn take(&self, device: &DeviceId) -> Option<StopOnDrop> {
        let driver = self.0.state().idle.remove(device)?.driver;
        // Whoever wants the device from here on is refused, not left waiting.
        driver.driver().claim.continuing();
        Some(driver)
    }

    /// Begins to stop the drivers kept for `project`, or for all of them, and has the runs under
    /// way stop theirs. `stopped` waits for it.
    pub(crate) fn let_go(&self, project: Option<&Path>) {
        let mut state = self.0.state();
        state.keepers.retain(|folder, keeper| {
            let goes = project.is_none_or(|project| project == folder);
            if goes {
                keeper.cancel();
            }
            !goes
        });
        // Dropping one begins its stop.
        state.idle.retain(|_, idle| !idle.keeper.is_cancelled());
    }

    pub(crate) fn is_empty(&self) -> bool {
        self.0.state().idle.is_empty()
    }

    pub(crate) fn list(&self) -> Vec<KeptDriver> {
        let state = self.0.state();
        let mut kept: Vec<KeptDriver> = state
            .idle
            .iter()
            .map(|(device, idle)| KeptDriver {
                device: device.clone(),
                stops_in: idle.expires.saturating_duration_since(Instant::now()),
            })
            .collect();
        kept.sort_by(|a, b| a.device.cmp(&b.device));
        kept
    }

    /// Waits for every stop in progress, those a cancelled preparation left behind included.
    pub(crate) async fn stopped(&self) {
        self.0.stopping.wait().await;
    }
}

/// Whether the driver is still in its `stay`, which ends here when it has lasted too long or
/// another process wants the device.
fn goes_on(shared: &Weak<Shared>, device: &DeviceId, stay: u64) -> bool {
    let Some(shared) = shared.upgrade() else {
        return false;
    };
    let mut state = shared.state();
    let Some(idle) = state.idle.get(device).filter(|idle| idle.stay == stay) else {
        return false;
    };
    let is_wanted = idle.driver.driver().claim.is_wanted();
    if !is_wanted && Instant::now() < idle.expires {
        return true;
    }
    tracing::debug!(%device, is_wanted, "kept driver stopped");
    // Under the lock: a `let_go` or a run that comes now finds it stopping, not gone.
    state.idle.remove(device);
    false
}

/// One preparation's way to the kept drivers, here or in the background service: the boot takes the
/// one on its device, if this session may use it and it still answers, and stops it otherwise.
pub(crate) struct Handover<'a> {
    kept: &'a KeptDrivers,
    /// Set when this session uses a driver kept here and leaves its own.
    keeper: Option<&'a Keeper>,
    /// Set when the background service does both for it.
    background: Option<(&'a Background, Platform)>,
    locale: &'a DeviceLocale,
    /// Here through every check of it, so a preparation dropped in one doesn't lose it.
    taken: Mutex<Option<StopOnDrop>>,
    lease: Mutex<Option<Lease>>,
}

impl<'a> Handover<'a> {
    pub(crate) fn new(
        kept: &'a KeptDrivers,
        keeper: Option<&'a Keeper>,
        locale: &'a DeviceLocale,
    ) -> Self {
        Self {
            kept,
            keeper,
            background: None,
            locale,
            taken: Mutex::new(None),
            lease: Mutex::new(None),
        }
    }

    #[must_use]
    pub(crate) fn with_background(
        mut self,
        background: Option<&'a Background>,
        platform: Platform,
    ) -> Self {
        self.background = background.map(|background| (background, platform));
        self
    }

    /// For a driver that takes the place of one the background service ran.
    fn with_lease(mut self, lease: Option<Lease>) -> Self {
        self.lease = Mutex::new(lease);
        self
    }

    fn slot(&self) -> MutexGuard<'_, Option<StopOnDrop>> {
        self.taken.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// The driver the boot took, if there is one, logging to this session's `log`; stopped
    /// instead if it isn't what `products` would start or no longer answers: the boot may have
    /// rebooted the device since it was taken.
    async fn reuse(
        &self,
        products: &Path,
        log: &Path,
        redaction: &SecretRedaction,
    ) -> Option<StopOnDrop> {
        let driver = self.slot().as_ref()?.driver().clone();
        let is_fit = driver.products == products
            && driver.seen.are_all_in(redaction)
            && driver.running.answers().await
            && driver.running.log_to(Some((log, redaction))).is_ok();
        let mut taken = self.slot().take()?;
        if is_fit {
            if let Some(driver) = &mut taken.driver {
                driver.seen = SeenSecrets::of(redaction);
            }
            tracing::info!(device = %driver.device, uses = driver.uses, "driver reused");
            return Some(taken);
        }
        taken.stop().await;
        // The claim is this session's now, and another driver comes next.
        driver.claim.continuing();
        None
    }

    fn lease(&self) -> Option<Lease> {
        let lease = self.lease.lock().unwrap_or_else(PoisonError::into_inner);
        lease.clone()
    }

    /// A driver of `products` on `device`: the kept one if it fits, else a new one, started in the
    /// background service when it holds the device.
    pub(crate) async fn start(
        &self,
        drivers: &dyn DriverLauncher,
        products: &Path,
        device: &DeviceId,
        claim: &Arc<dyn DeviceClaim>,
        log: &Path,
        redaction: &SecretRedaction,
    ) -> Result<StopOnDrop, CrampetError> {
        if let Some(kept) = self.reuse(products, log, redaction).await {
            return Ok(kept);
        }
        let lease = self.lease();
        // One stopped before on this claim left it marked as ending.
        claim.continuing();
        let running = match &lease {
            Some(lease) => lease.start(drivers, products, log, redaction).await?,
            None => Arc::from(
                drivers
                    .start(products, device, Arc::clone(claim), log, redaction)
                    .await?,
            ),
        };
        Ok(self.kept.guard(ReusableDriver {
            running,
            claim: Arc::clone(claim),
            device: device.clone(),
            locale: self.locale.clone(),
            products: products.to_owned(),
            uses: 0,
            seen: SeenSecrets::of(redaction),
            lease,
        }))
    }

    /// `KeptDrivers::keep`, for a driver this preparation started.
    pub(crate) async fn keep(&self, driver: StopOnDrop, keeper: &Keeper) {
        self.kept.keep(driver.release(), keeper).await;
    }

    /// After a preparation that failed, with the driver it `started` if it got that far: no
    /// session has driven with it, so it's as good as it was.
    pub(crate) async fn give_back(&self, started: Option<StopOnDrop>) {
        if let Some(lease) = self.lease() {
            drop(started.map(StopOnDrop::release));
            lease.release(false).await;
            return;
        }
        let Some(driver) = started.or_else(|| self.slot().take()) else {
            return;
        };
        if let Some(keeper) = self.keeper {
            self.kept.rest(driver.release(), keeper).await;
        } else {
            driver.stop().await;
        }
    }
}

impl Handover<'_> {
    /// The claim of the driver kept here, if this session can use it.
    pub(crate) async fn take_kept(&self, device: &DeviceId) -> Option<Arc<dyn DeviceClaim>> {
        let kept = self.kept.take(device)?;
        let driver = kept.driver().clone();
        *self.slot() = Some(kept);
        if self.keeper.is_some() && driver.locale == *self.locale && driver.running.answers().await
        {
            return Some(driver.claim);
        }
        tracing::debug!(%device, "kept driver stopped: this session can't use it");
        // Its claim goes with it: the boot claims the device anew.
        drop(driver);
        let kept = self.slot().take()?;
        kept.stop().await;
        None
    }
}

#[async_trait]
impl HeldDevices for Handover<'_> {
    async fn take(&self, device: &DeviceId) -> Option<Arc<dyn DeviceClaim>> {
        if let Some(claim) = self.take_kept(device).await {
            return Some(claim);
        }
        let (background, platform) = self.background?;
        let lease = background.lease(platform, device, self.locale).await?;
        let claim = lease.claim();
        *self.lease.lock().unwrap_or_else(PoisonError::into_inner) = Some(lease);
        Some(claim)
    }
}

#[cfg(test)]
mod tests;
