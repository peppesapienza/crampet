//! Drivers that outlive the run that started them, for the next one on their device (ADR-0019).
//! Nothing outlives the engine: whoever keeps drivers ends with `Engine::shutdown`.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError, Weak};
use std::time::Duration;

use async_trait::async_trait;
use crampet_device::{DeviceClaim, DeviceId, DeviceLocale, HeldDevices, LaunchedDriver};
use crampet_primitives::SecretRedaction;
use tokio::runtime::Handle;
use tokio::task::JoinHandle;
use tokio_util::task::TaskTracker;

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
    kept: u64,
}

struct Idle {
    driver: StopOnDrop,
    /// Tells this stay from the driver's earlier ones, whose timers may still be running.
    stay: u64,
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

    pub(crate) fn guard(&self, driver: ReusableDriver) -> StopOnDrop {
        StopOnDrop {
            driver: Some(driver),
            stopping: self.0.stopping.clone(),
        }
    }

    /// Keeps `driver`, which has just served a run, for the next one on its device, or stops it
    /// when it's worn out or gone.
    pub(crate) async fn keep(&self, mut driver: ReusableDriver) {
        driver.uses += 1;
        self.rest(driver).await;
    }

    async fn rest(&self, driver: ReusableDriver) {
        let (uses, device) = (driver.uses, driver.device.clone());
        let is_fit = uses < Self::MAX_USES
            && !driver.running.has_exited().await
            && driver.running.log_to(None).is_ok();
        let driver = self.guard(driver);
        if !is_fit {
            tracing::debug!(%device, uses, "driver not kept");
            driver.stop().await;
            return;
        }
        let stay = {
            let mut state = self.0.state();
            state.kept += 1;
            let stay = state.kept;
            state.idle.insert(device.clone(), Idle { driver, stay });
            stay
        };
        tracing::debug!(%device, uses, "driver kept for the next run");
        let shared = Arc::downgrade(&self.0);
        // A timer of its own: nothing awaits an idle driver. It holds the drivers only weakly.
        tokio::spawn(async move {
            tokio::time::sleep(Self::IDLE_LIMIT).await;
            stop_expired(&shared, &device, stay);
        });
    }

    fn take(&self, device: &DeviceId) -> Option<StopOnDrop> {
        self.0.state().idle.remove(device).map(|idle| idle.driver)
    }

    pub(crate) async fn stop_all(&self) {
        let idle = std::mem::take(&mut self.0.state().idle);
        // Dropping one begins its stop.
        drop(idle);
        self.stopped().await;
    }

    /// Waits for every stop in progress, those a cancelled preparation left behind included.
    pub(crate) async fn stopped(&self) {
        self.0.stopping.wait().await;
    }
}

/// Ends a stay that lasted too long, unless the driver has been used since.
fn stop_expired(shared: &Weak<Shared>, device: &DeviceId, stay: u64) {
    let Some(shared) = shared.upgrade() else {
        return;
    };
    let mut state = shared.state();
    if state.idle.get(device).is_some_and(|idle| idle.stay == stay) {
        tracing::debug!(%device, "driver idle for too long");
        // Under the lock: a `stop_all` or a run that comes now finds it stopping, not gone.
        state.idle.remove(device);
    }
}

/// One preparation's way to the kept drivers: the boot takes the one on its device, if this
/// session may use it and it still answers, and stops it otherwise.
pub(crate) struct Handover<'a> {
    kept: &'a KeptDrivers,
    /// Whether this session uses a kept driver and leaves its own.
    keeps_driver: bool,
    locale: &'a DeviceLocale,
    /// Here through every check of it, so a preparation dropped in one doesn't lose it.
    taken: Mutex<Option<StopOnDrop>>,
}

impl<'a> Handover<'a> {
    pub(crate) fn new(kept: &'a KeptDrivers, keeps_driver: bool, locale: &'a DeviceLocale) -> Self {
        Self {
            kept,
            keeps_driver,
            locale,
            taken: Mutex::new(None),
        }
    }

    fn slot(&self) -> MutexGuard<'_, Option<StopOnDrop>> {
        self.taken.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// The driver the boot took, if there is one, logging to this session's `log`; stopped
    /// instead if it isn't what `products` would start or no longer answers: the boot may have
    /// rebooted the device since it was taken.
    pub(crate) async fn reuse(
        &self,
        products: &Path,
        log: &Path,
        redaction: &SecretRedaction,
    ) -> Option<StopOnDrop> {
        let driver = self.slot().as_ref()?.driver().clone();
        let is_fit = driver.products == products
            && driver.running.answers().await
            && driver.running.log_to(Some((log, redaction))).is_ok();
        let taken = self.slot().take()?;
        if is_fit {
            tracing::info!(device = %driver.device, uses = driver.uses, "driver reused");
            return Some(taken);
        }
        taken.stop().await;
        // The claim is this session's now, and another driver comes next.
        driver.claim.continuing();
        None
    }

    pub(crate) fn guard(&self, driver: ReusableDriver) -> StopOnDrop {
        self.kept.guard(driver)
    }

    /// After a preparation that failed, with the driver it `started` if it got that far: no
    /// session has driven with it, so it's as good as it was.
    pub(crate) async fn give_back(&self, started: Option<StopOnDrop>) {
        let Some(driver) = started.or_else(|| self.slot().take()) else {
            return;
        };
        if self.keeps_driver {
            self.kept.rest(driver.release()).await;
        } else {
            driver.stop().await;
        }
    }
}

#[async_trait]
impl HeldDevices for Handover<'_> {
    async fn take(&self, device: &DeviceId) -> Option<Arc<dyn DeviceClaim>> {
        let kept = self.kept.take(device)?;
        let driver = kept.driver().clone();
        *self.slot() = Some(kept);
        if self.keeps_driver && driver.locale == *self.locale && driver.running.answers().await {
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

#[cfg(test)]
mod tests;
