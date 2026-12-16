//! Getting a device ready to be driven: what a run, an authoring session and a device session
//! all start from.

use std::future::Future;
use std::path::{Path, PathBuf};
use std::pin::Pin;
use std::sync::Arc;
use std::time::Instant;

use crampet_device::{BootedDevice, DeviceSpec, LaunchedDriver};
use crampet_primitives::error::Code;
use crampet_primitives::{CrampetError, Platform, SecretRedaction};
use crampet_projects::{Build, Project};

use crate::adapters::PlatformAdapters;
use crate::pipeline::PreparedDevice;
use crate::{Engine, elapsed_ms};

impl Engine {
    /// Boots `spec`, builds the app and the driver, installs the app and starts the driver,
    /// writing the driver's log to `driver_log` with `redaction`'s secrets hidden (D43).
    ///
    /// The driver needs the simulator and its own products, not the app, so it starts as soon as
    /// both are there, while the app builds and installs. `building` is called before anything
    /// starts, `preparing_device` once both builds are done; `driver_up` gets the driver the
    /// moment it is healthy, so a caller that is cancelled before this returns can still stop it.
    /// On failure, and when this is dropped, nothing is left running.
    ///
    /// Errors come in the order the work used to run in: a build's (the app's, then the
    /// driver's), the boot's, the install's, the driver start's. Except a device that can't be
    /// used, another session's most likely: no build helps, so it doesn't wait for one.
    #[expect(clippy::too_many_arguments, reason = "two phase callbacks and a hook")]
    pub(crate) async fn prepare_device(
        &self,
        project: &Project,
        platform: Platform,
        spec: &DeviceSpec,
        driver_log: &Path,
        redaction: &SecretRedaction,
        building: impl FnOnce() -> Result<(), CrampetError>,
        preparing_device: impl FnOnce() -> Result<(), CrampetError>,
        driver_up: impl Fn(&Arc<dyn LaunchedDriver>),
    ) -> Result<PreparedDevice, CrampetError> {
        let adapters = self.adapters().on(platform)?;
        let started = Instant::now();
        building()?;
        // The device adapter logs the boot, the install and the driver's start; the engine logs
        // the whole phase.
        let mut work = Work::begin(
            adapters,
            self.build(project, platform, false),
            spec,
            driver_log,
            redaction,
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
    driver_log: &'a Path,
    redaction: &'a SecretRedaction,
    boot: Task<'a, BootedDevice>,
    app_build: Task<'a, Build>,
    driver_build: Task<'a, PathBuf>,
    install: Task<'a, ()>,
    start: Task<'a, Arc<dyn LaunchedDriver>>,
    /// The driver from the moment it is up until it's handed over.
    driver: StopOnDrop,
}

impl<'a> Work<'a> {
    fn begin(
        adapters: &'a PlatformAdapters,
        app_build: impl Future<Output = Result<Build, CrampetError>> + Send + 'a,
        spec: &'a DeviceSpec,
        driver_log: &'a Path,
        redaction: &'a SecretRedaction,
    ) -> Self {
        Self {
            adapters,
            driver_log,
            redaction,
            boot: Task::running(adapters.devices.boot(spec)),
            app_build: Task::running(app_build),
            driver_build: Task::running(adapters.drivers.build()),
            install: Task::Idle,
            start: Task::Idle,
            driver: StopOnDrop::default(),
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
        let Some(BootedDevice { info, claim }) = self.boot.value() else {
            return;
        };
        if self.start.is_idle()
            && let Some(xctestrun) = self.driver_build.value()
        {
            let (drivers, id) = (Arc::clone(&self.adapters.drivers), info.id.clone());
            let (xctestrun, log, redaction) = (xctestrun.clone(), self.driver_log, self.redaction);
            let claim = Arc::clone(claim);
            self.start = Task::running(async move {
                let driver = drivers
                    .start(&xctestrun, &id, claim, log, redaction)
                    .await?;
                Ok(Arc::from(driver))
            });
        }
        if self.install.is_idle()
            && let Some(build) = self.app_build.value()
        {
            let (devices, id) = (Arc::clone(&self.adapters.devices), info.id.clone());
            let artifact = build.artifact.clone();
            self.install = Task::running(async move { devices.install(&artifact, &id).await });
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
            && !self.driver.is_armed()
        {
            driver_up(driver);
            self.driver.arm(Arc::clone(driver));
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

    /// Stops the driver if it is up and drops what is running, a driver's start included: that
    /// stops its process tree.
    async fn abandon(self) {
        self.driver.stop().await;
    }

    fn into_prepared(mut self) -> PreparedDevice {
        // The driver holds the claim from here on.
        let info = self.boot.take().expect("the boot is done").info;
        let build = self.app_build.take().expect("the app's build is done");
        let driver = self.driver.release().expect("the driver is up");
        PreparedDevice {
            info,
            build,
            driver,
        }
    }
}

/// The driver, stopped if this is dropped holding it: a cancelled preparation can't await.
#[derive(Default)]
struct StopOnDrop(Option<Arc<dyn LaunchedDriver>>);

impl StopOnDrop {
    fn is_armed(&self) -> bool {
        self.0.is_some()
    }

    fn arm(&mut self, driver: Arc<dyn LaunchedDriver>) {
        self.0 = Some(driver);
    }

    async fn stop(mut self) {
        if let Some(driver) = self.0.take() {
            driver.stop().await;
        }
    }

    fn release(&mut self) -> Option<Arc<dyn LaunchedDriver>> {
        self.0.take()
    }
}

impl Drop for StopOnDrop {
    fn drop(&mut self) {
        let Some(driver) = self.0.take() else {
            return;
        };
        // A drop can't await the stop, and no caller holds the driver yet to do it: structured
        // concurrency has no scope to join this in.
        if let Ok(runtime) = tokio::runtime::Handle::try_current() {
            runtime.spawn(async move { driver.stop().await });
        }
    }
}
