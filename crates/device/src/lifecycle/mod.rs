mod claim;
mod device_info;
mod evidence;
mod locale;
mod settings;

use std::collections::HashMap;
use std::path::Path;
use std::sync::Arc;
use std::time::SystemTime;

use async_trait::async_trait;
use crampet_primitives::{CrampetError, Permission, permission};

pub use claim::{BootedDevice, DeviceClaim, HeldDevices};
pub use device_info::{DeviceId, DeviceInfo, DeviceSpec, DeviceState, OsVersion};
pub use evidence::{CrashReport, LogLevel, LogLine};
pub use locale::DeviceLocale;
pub use settings::{Appearance, BatteryState, DeviceSettings, StatusBar};

/// Device lifecycle outside the app's UI: find, boot, prepare, install, launch, permissions, and
/// the evidence a run collects (screenshots, video, logs, crash reports). iOS: `SimctlLifecycle`.
///
/// Errors are `CrampetError`s. App ids are platform app identifiers (a bundle id on iOS).
#[async_trait]
pub trait DeviceLifecycle: Send + Sync {
    async fn list(&self) -> Result<Vec<DeviceInfo>, CrampetError>;

    /// Selects a device for `spec` (see `DeviceSpec::select`), creating one of its model when
    /// none matches, boots it unless it already is, sets its locale to `spec.locale` (rebooting
    /// when that changes it), and returns it, booted, once it has finished booting. Fails with
    /// `DEVICE_NOT_FOUND` when nothing matches and the platform can't create the model.
    ///
    /// The device is claimed before anything on it changes, and stays so until the claim is
    /// dropped. `DEVICE_UNAVAILABLE` at once when another session, in this process or another,
    /// has it. A claim `held` has on it is taken over instead.
    async fn boot(
        &self,
        spec: &DeviceSpec,
        held: &dyn HeldDevices,
    ) -> Result<BootedDevice, CrampetError>;

    /// Claims the device `id` for a process that keeps its driver but doesn't boot it, as `boot`
    /// does for one that does both.
    async fn claim(&self, id: &DeviceId) -> Result<Arc<dyn DeviceClaim>, CrampetError>;

    /// Deletes the devices `boot` created and returns them. `DEVICE_UNAVAILABLE` when a session has
    /// one, after deleting the others.
    async fn delete_created(&self) -> Result<Vec<DeviceInfo>, CrampetError>;

    /// Does nothing when the device is already shut down.
    async fn shutdown(&self, id: &DeviceId) -> Result<(), CrampetError>;

    /// Installs an app build (a `.app` bundle on iOS), replacing any installed copy.
    async fn install(&self, artifact: &Path, id: &DeviceId) -> Result<(), CrampetError>;

    /// Removes the app with its data. Succeeds when it isn't installed, as simctl does.
    async fn uninstall(&self, app_id: &str, id: &DeviceId) -> Result<(), CrampetError>;

    /// Launches the app, terminating a running copy first. `environment` reaches the app
    /// process.
    async fn launch(
        &self,
        app_id: &str,
        id: &DeviceId,
        arguments: &[String],
        environment: &HashMap<String, String>,
    ) -> Result<(), CrampetError>;

    /// Does nothing when the app isn't running.
    async fn terminate(&self, app_id: &str, id: &DeviceId) -> Result<(), CrampetError>;

    async fn open_url(&self, url: &str, id: &DeviceId) -> Result<(), CrampetError>;

    /// PNG of the current screen.
    async fn screenshot(&self, id: &DeviceId) -> Result<Vec<u8>, CrampetError>;

    /// Applies appearance and status bar; `None` settings are left as they are.
    async fn prepare(&self, id: &DeviceId, settings: &DeviceSettings) -> Result<(), CrampetError>;

    /// Sets a permission without a prompt. Some changes terminate the app if it's running. Fails
    /// with `UNSUPPORTED` for a permission the platform can't set this way.
    async fn set_permission(
        &self,
        permission: Permission,
        state: permission::State,
        app_id: &str,
        id: &DeviceId,
    ) -> Result<(), CrampetError>;

    /// Starts recording the screen to `file` (replacing it); returns once recording has started.
    async fn start_video(
        &self,
        id: &DeviceId,
        file: &Path,
    ) -> Result<Box<dyn DeviceRecording>, CrampetError>;

    /// The app's log lines since `since`, oldest first, including those from the platform's
    /// frameworks in its process (`LogLine::is_system`).
    async fn app_logs(
        &self,
        app_id: &str,
        id: &DeviceId,
        since: SystemTime,
    ) -> Result<Vec<LogLine>, CrampetError>;

    /// Crash reports of the app on this device since `since`, oldest first. The platform writes
    /// a report a few seconds after the crash: a caller that just saw the app die wants
    /// `crash_report`, which waits for it.
    async fn crash_reports(
        &self,
        app_id: &str,
        id: &DeviceId,
        since: SystemTime,
    ) -> Result<Vec<CrashReport>, CrampetError>;

    /// The app's latest crash report since `since`, waiting as long as the platform takes to
    /// write one; `None` when none arrives.
    async fn crash_report(
        &self,
        app_id: &str,
        id: &DeviceId,
        since: SystemTime,
    ) -> Result<Option<CrashReport>, CrampetError>;

    /// Uninstalls and installs the app again: its data, settings and permissions start fresh.
    async fn reinstall(
        &self,
        app_id: &str,
        build: &Path,
        id: &DeviceId,
    ) -> Result<(), CrampetError> {
        self.uninstall(app_id, id).await?;
        self.install(build, id).await
    }
}

/// A screen recording in progress. The file is complete only after `stop` returns.
#[async_trait]
pub trait DeviceRecording: Send + Sync {
    fn file(&self) -> &Path;

    /// Stops recording and finalises the file. Fails if the file wasn't written.
    async fn stop(&self) -> Result<(), CrampetError>;
}
