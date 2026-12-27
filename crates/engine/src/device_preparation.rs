//! Getting a device ready to be driven: what a run, an authoring session and a device session
//! all start from.

use std::collections::BTreeSet;
use std::future::Future;
use std::path::{Path, PathBuf};
use std::pin::Pin;
use std::sync::Arc;
use std::time::Instant;

use crampet_device::{BootedDevice, DeviceInfo, DeviceSpec, LaunchedDriver};
use crampet_primitives::error::Code;
use crampet_primitives::{CrampetError, Platform, SecretRedaction, SystemService};
use crampet_projects::{Build, Project};

use crate::adapters::PlatformAdapters;
use crate::background::Background;
use crate::kept_drivers::{Handover, Keeper, ReusableDriver, StopOnDrop};
use crate::{Engine, elapsed_ms};

/// A device ready to be driven: booted, the app installed, the driver up.
pub(crate) struct PreparedDevice {
    pub(crate) info: DeviceInfo,
    pub(crate) services_off: BTreeSet<SystemService>,
    pub(crate) build: Build,
    pub(crate) driver: ReusableDriver,
}

/// What to prepare, and for whom.
pub(crate) struct Preparation<'a> {
    pub(crate) project: &'a Project,
    pub(crate) platform: Platform,
    pub(crate) spec: &'a DeviceSpec,
    /// The driver's log, with `redaction`'s secrets hidden (D43).
    pub(crate) driver_log: &'a Path,
    pub(crate) redaction: &'a SecretRedaction,
    /// `KeepsDriver::InProcess`: a driver kept on the device is used instead of a new one.
    pub(crate) keeper: Option<&'a Keeper>,
    /// `KeepsDriver::InBackground`: the same, with those of the background service.
    pub(crate) background: Option<&'a Background>,
    /// The app to install with none of its data, by id; `None` keeps what's there. The driver
    /// starts meanwhile, so it costs less here than in the first flow (#360).
    pub(crate) clears_state_of: Option<&'a str>,
}

impl Engine {
    /// Boots the device, builds the app and the driver, installs the app and starts the driver.
    ///
    /// The driver needs the simulator and its own products, not the app, so it starts as soon as
    /// both are there, while the app builds and installs. `building` is called before anything
    /// starts, `preparing_device` once both builds are done; `driver_up` gets the driver the
    /// moment it is healthy, so a caller that is cancelled before this returns can still stop it.
    /// On failure the driver is stopped, or kept if there's a `keeper`. When this is dropped it's
    /// stopped in the background: `KeptDrivers::stopped` waits for that.
    ///
    /// Errors come in the order the work used to run in: a build's (the app's, then the
    /// driver's), the boot's, the install's, the driver start's. Except a device that can't be
    /// used, another session's most likely: no build helps, so it doesn't wait for one.
    pub(crate) async fn prepare_device(
        &self,
        preparation: Preparation<'_>,
        building: impl FnOnce() -> Result<(), CrampetError>,
        preparing_device: impl FnOnce() -> Result<(), CrampetError>,
        driver_up: impl Fn(&Arc<dyn LaunchedDriver>),
    ) -> Result<PreparedDevice, CrampetError> {
        let adapters = self.adapters().on(preparation.platform)?;
        let handover = Handover::new(
            self.kept_drivers(),
            preparation.keeper,
            &preparation.spec.locale,
        )
        .with_background(preparation.background, preparation.platform);
        let started = Instant::now();
        building()?;
        // The device adapter logs the boot, the install and the driver's start; the engine logs
        // the whole phase.
        let mut work = Work::begin(
            adapters,
            self.build(preparation.project, preparation.platform, false),
            &preparation,
            &handover,
        );

        while !work.builds_are_done() && work.unusable_device().is_none() {
            work.start_what_is_ready();
            work.advance(&driver_up).await;
        }
        let announced = match work.build_error().or_else(|| work.unusable_device()) {
            Some(error) => Err(error),
            None => preparing_device(),
        };
        if let Err(error) = announced {
            work.abandon().await;
            return Err(error);
        }

        loop {
            work.start_what_is_ready();
            match work.outcome() {
                Some(Ok(())) => {
                    let prepared = work.into_prepared();
                    tracing::info!(
                        device = %prepared.info.name,
                        os = %prepared.info.os_version,
                        elapsed_ms = elapsed_ms(started),
                        "device prepared"
                    );
                    return Ok(prepared);
                }
                Some(Err(error)) => {
                    work.abandon().await;
                    return Err(error);
                }
                None => work.advance(&driver_up).await,
            }
        }
    }
}

type Boxed<'a, T> = Pin<Box<dyn Future<Output = Result<T, CrampetError>> + Send + 'a>>;

/// One piece of the preparation, polled in place so a `select!` that drops its wait loses
/// nothing.
enum Task<'a, T> {
    Idle,
    Running(Boxed<'a, T>),
    Done(Result<T, CrampetError>),
}

impl<'a, T> Task<'a, T> {
    fn running(work: impl Future<Output = Result<T, CrampetError>> + Send + 'a) -> Self {
        Self::Running(Box::pin(work))
    }

    fn is_idle(&self) -> bool {
        matches!(self, Self::Idle)
    }

    fn is_done(&self) -> bool {
        matches!(self, Self::Done(_))
    }

    fn value(&self) -> Option<&T> {
        match self {
            Self::Done(Ok(value)) => Some(value),
            _ => None,
        }
    }

    fn error(&self) -> Option<&CrampetError> {
        match self {
            Self::Done(Err(error)) => Some(error),
            _ => None,
        }
    }

    /// Ends when a running task does; never for one that isn't running.
    async fn finished(&mut self) {
        let Self::Running(work) = self else {
            return std::future::pending().await;
        };
        let result = work.as_mut().await;
        *self = Self::Done(result);
    }

    fn take(&mut self) -> Option<T> {
        match std::mem::replace(self, Self::Idle) {
            Self::Done(Ok(value)) => Some(value),
            _ => None,
        }
    }
}

/// The preparation's pieces, and what each waits for: the install for the app's build and the
/// boot, the driver's start for the driver's build and the boot.
struct Work<'a> {
    adapters: &'a PlatformAdapters,
    preparation: &'a Preparation<'a>,
    boot: Task<'a, BootedDevice>,
    app_build: Task<'a, Build>,
    driver_build: Task<'a, PathBuf>,
    install: Task<'a, ()>,
    start: Task<'a, StopOnDrop>,
    /// Whether `driver_up` has had the driver.
    is_announced: bool,
    handover: &'a Handover<'a>,
}

impl<'a> Work<'a> {
    fn begin(
        adapters: &'a PlatformAdapters,
        app_build: impl Future<Output = Result<Build, CrampetError>> + Send + 'a,
        preparation: &'a Preparation<'a>,
        handover: &'a Handover<'a>,
    ) -> Self {
        Self {
            adapters,
            preparation,
            boot: Task::running(adapters.devices.boot(preparation.spec, handover)),
            app_build: Task::running(app_build),
            driver_build: Task::running(adapters.drivers.build()),
            install: Task::Idle,
            start: Task::Idle,
            is_announced: false,
            handover,
        }
    }

    fn builds_are_done(&self) -> bool {
        self.app_build.is_done() && self.driver_build.is_done()
    }

    fn build_error(&self) -> Option<CrampetError> {
        self.app_build
            .error()
            .or_else(|| self.driver_build.error())
            .cloned()
    }

    fn unusable_device(&self) -> Option<CrampetError> {
        self.boot
            .error()
            .filter(|error| error.code == Code::DeviceUnavailable)
            .cloned()
    }

    /// Starts the install and the driver, each once what it needs is there.
    fn start_what_is_ready(&mut self) {
        let Some(BootedDevice { info, claim, .. }) = self.boot.value() else {
            return;
        };
        if self.start.is_idle()
            && let Some(products) = self.driver_build.value()
        {
            let (drivers, id) = (Arc::clone(&self.adapters.drivers), info.id.clone());
            let (products, claim) = (products.clone(), Arc::clone(claim));
            let Preparation {
                driver_log: log,
                redaction,
                ..
            } = *self.preparation;
            let handover = self.handover;
            self.start = Task::running(async move {
                handover
                    .start(drivers.as_ref(), &products, &id, &claim, log, redaction)
                    .await
            });
        }
        if self.install.is_idle()
            && let Some(build) = self.app_build.value()
        {
            let (devices, id) = (Arc::clone(&self.adapters.devices), info.id.clone());
            let artifact = build.artifact.clone();
            let clears_state_of = self.preparation.clears_state_of;
            self.install = Task::running(async move {
                match clears_state_of {
                    Some(app_id) => devices.reinstall(app_id, &artifact, &id).await,
                    None => devices.install(&artifact, &id).await,
                }
            });
        }
    }

    /// Waits for any running piece to end, and takes the driver in as soon as it is up.
    async fn advance(&mut self, driver_up: &impl Fn(&Arc<dyn LaunchedDriver>)) {
        tokio::select! {
            () = self.boot.finished() => {}
            () = self.app_build.finished() => {}
            () = self.driver_build.finished() => {}
            () = self.install.finished() => {}
            () = self.start.finished() => {}
        }
        if let Some(driver) = self.start.value()
            && !self.is_announced
        {
            driver_up(&driver.driver().running);
            self.is_announced = true;
        }
    }

    /// `None` while it can still change: a failure is reported as soon as nothing before it in
    /// the error order can still fail.
    fn outcome(&self) -> Option<Result<(), CrampetError>> {
        if let Some(error) = self.boot.error().or_else(|| self.install.error()) {
            return Some(Err(error.clone()));
        }
        if let Some(error) = self.start.error() {
            return self.install.is_done().then(|| Err(error.clone()));
        }
        (self.install.is_done() && self.start.is_done()).then_some(Ok(()))
    }

    /// Gives up the driver if there is one and drops what is running, a driver's start included:
    /// that stops its process tree.
    async fn abandon(mut self) {
        let (handover, started) = (self.handover, self.start.take());
        drop(self);
        handover.give_back(started).await;
    }

    fn into_prepared(mut self) -> PreparedDevice {
        // The driver holds the claim from here on.
        let BootedDevice {
            info, services_off, ..
        } = self.boot.take().expect("the boot is done");
        let build = self.app_build.take().expect("the app's build is done");
        let driver = self.start.take().expect("the driver is up").release();
        PreparedDevice {
            info,
            services_off,
            build,
            driver,
        }
    }
}
