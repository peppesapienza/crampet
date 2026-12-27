//! `SimctlLifecycle`: the `DeviceLifecycle` port on `xcrun simctl` and the host's crash reports.

mod claim;
mod crashes;
mod creating;
mod logs;
mod services;
mod settings;
mod timestamp;
mod video;

use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant, SystemTime};

use async_trait::async_trait;
use crampet_device::{
    BootedDevice, CrashReport, DeviceClaim, DeviceId, DeviceInfo, DeviceLifecycle, DeviceRecording,
    DeviceSettings, DeviceSpec, DeviceState, HeldDevices, LogLine, OsVersion,
};
use crampet_primitives::error::Code;
use crampet_primitives::{CrampetError, Permission, permission};
use crampet_processes::{ProcessOutput, ProcessRunner, ProcessRunning};
use serde::Deserialize;
use serde::de::DeserializeOwned;

use crate::build::application_support;
use crate::choosing::available_hint;
use crate::elapsed_ms;
use crate::toolchain::xcrun;

pub(crate) use timestamp::parse_simctl_timestamp;
pub use video::VideoRecording;

/// `DeviceLifecycle` for iOS simulators, on `xcrun simctl` and the host's crash reports, through
/// a `ProcessRunning` so tests can replay recorded output. Failures are `PROCESS_FAILED` (with
/// simctl's message) or `TIMEOUT`.
#[derive(Debug, Clone)]
pub struct SimctlLifecycle {
    runner: Arc<dyn ProcessRunning>,
    /// Default timeout for quick commands.
    pub timeout: Duration,
    /// Budget for `bootstatus -b` (a cold boot after a runtime update can take minutes).
    pub boot_timeout: Duration,
    /// Where the host writes crash reports, simulator apps' included.
    pub crash_reports_directory: PathBuf,
    /// Where each simulator's claim is: one place for every Crampet this user runs, whatever its
    /// store, as they share the simulators.
    claims_directory: PathBuf,
    /// Where `CoreSimulator` keeps each simulator's launchd overrides.
    overrides_directory: PathBuf,
}

impl Default for SimctlLifecycle {
    fn default() -> Self {
        Self::new(ProcessRunner::default())
    }
}

/// How a `simctl` call runs: its environment, timeout and whether a failure is an error.
#[derive(Default)]
struct Call {
    environment: BTreeMap<String, String>,
    timeout: Option<Duration>,
    unchecked: bool,
}

impl SimctlLifecycle {
    pub fn new(runner: impl ProcessRunning + 'static) -> Self {
        Self {
            runner: Arc::new(runner),
            timeout: Duration::from_secs(60),
            boot_timeout: Duration::from_secs(300),
            crash_reports_directory: host_crash_reports(),
            claims_directory: application_support().join("Crampet/simulators"),
            overrides_directory: PathBuf::from("/private/var/tmp"),
        }
    }

    #[must_use]
    pub fn with_claims_directory(mut self, directory: impl Into<PathBuf>) -> Self {
        self.claims_directory = directory.into();
        self
    }

    #[must_use]
    pub fn with_overrides_directory(mut self, directory: impl Into<PathBuf>) -> Self {
        self.overrides_directory = directory.into();
        self
    }

    #[must_use]
    pub fn with_crash_reports_directory(mut self, directory: impl Into<PathBuf>) -> Self {
        self.crash_reports_directory = directory.into();
        self
    }

    /// Without `models`, each device's model is its name: the device types it takes from are
    /// four times the devices' output, which polling for a state doesn't need.
    async fn list_devices(&self, models: bool) -> Result<Vec<DeviceInfo>, CrampetError> {
        let mut arguments = vec!["list", "-j"];
        if models {
            arguments.push("devicetypes");
        }
        arguments.push("devices");
        devices_from_simctl_list(&self.simctl(&arguments).await?.stdout)
    }

    async fn simctl(&self, arguments: &[&str]) -> Result<ProcessOutput, CrampetError> {
        self.simctl_with(arguments, Call::default()).await
    }

    async fn simctl_unchecked(&self, arguments: &[&str]) -> Result<ProcessOutput, CrampetError> {
        let call = Call {
            unchecked: true,
            ..Call::default()
        };
        self.simctl_with(arguments, call).await
    }

    async fn simctl_with(
        &self,
        arguments: &[&str],
        call: Call,
    ) -> Result<ProcessOutput, CrampetError> {
        let command = xcrun(
            std::iter::once("simctl").chain(arguments.iter().copied()),
            call.environment,
        );
        self.runner
            .run(
                &command,
                Some(call.timeout.unwrap_or(self.timeout)),
                !call.unchecked,
            )
            .await
    }

    async fn bootstatus(&self, id: &DeviceId) -> Result<(), CrampetError> {
        let call = Call {
            timeout: Some(self.boot_timeout),
            ..Call::default()
        };
        self.simctl_with(&["bootstatus", id.as_str(), "-b"], call)
            .await
            .map(drop)
    }
}

/// Fails with `output`'s failure unless it succeeded or its stderr says `tolerated`.
fn tolerating(output: &ProcessOutput, tolerated: &str) -> Result<(), CrampetError> {
    if output.succeeded() || output.stderr_text().contains(tolerated) {
        Ok(())
    } else {
        Err(output.failure())
    }
}

/// `~/Library/Logs/DiagnosticReports`.
fn host_crash_reports() -> PathBuf {
    crate::files::home().join("Library/Logs/DiagnosticReports")
}

#[async_trait]
impl DeviceLifecycle for SimctlLifecycle {
    /// iOS simulators only (watchOS/tvOS/visionOS ones are skipped), including unavailable ones.
    async fn list(&self) -> Result<Vec<DeviceInfo>, CrampetError> {
        self.list_devices(true).await
    }

    /// Creates the simulator a model spec needs when none matches (#199).
    async fn boot(
        &self,
        spec: &DeviceSpec,
        held: &dyn HeldDevices,
    ) -> Result<BootedDevice, CrampetError> {
        let started = Instant::now();
        let devices = self.list().await?;
        // A simulator without some services is never picked by a spec that doesn't say so, and
        // one Crampet didn't create is never changed (D84).
        let is_reduced = spec.id.is_none() && !spec.services_off.is_empty();
        let usable: Vec<DeviceInfo> = devices
            .iter()
            .filter(|device| spec.id.is_some() || creating::is_reduced(device) == is_reduced)
            .cloned()
            .collect();
        let device = match (spec.select(&usable), &spec.model) {
            (Some(found), _) => {
                tracing::debug!(
                    udid = %found.id,
                    name = %found.name,
                    candidates = devices.len(),
                    "simulator picked: matches the spec"
                );
                found.clone()
            }
            (None, Some(model)) => {
                tracing::debug!(model, "simulator picked: none matches, creating one");
                self.create(model, spec.os_version.as_ref(), is_reduced)
                    .await?
            }
            (None, None) => {
                return Err(CrampetError::new(
                    Code::DeviceNotFound,
                    format!("No available iOS simulator matches {spec}"),
                )
                .with_hint(available_hint(&devices)));
            }
        };
        let claim = match held.take(&device.id).await {
            Some(claim) => claim,
            None => Arc::new(self.claim_named(&device.id, &device.name).await?),
        };
        let was_booted = if is_reduced {
            self.turn_off(&spec.services_off, &device.id).await?
        } else {
            device.state == DeviceState::Booted
        };
        if !was_booted {
            let output = self.simctl_unchecked(&["boot", device.id.as_str()]).await?;
            tolerating(&output, "current state: Booted")?;
        }
        // Cheap when already booted; otherwise waits for SpringBoard and the data migrator.
        self.bootstatus(&device.id).await?;
        self.pin(&spec.locale, &device.id).await?;
        // One picked by its id too: what's off there explains a failure as well.
        let services_off = if creating::is_reduced(&device) {
            self.really_off(&spec.services_off, &device.id).await
        } else {
            BTreeSet::new()
        };
        tracing::info!(
            udid = %device.id,
            name = %device.name,
            services_off = services_off.len(),
            elapsed_ms = elapsed_ms(started),
            "simulator {}",
            if was_booted { "already booted" } else { "booted" }
        );
        Ok(BootedDevice {
            info: DeviceInfo {
                state: DeviceState::Booted,
                ..device
            },
            claim,
            services_off,
        })
    }

    async fn claim(&self, id: &DeviceId) -> Result<Arc<dyn DeviceClaim>, CrampetError> {
        Ok(Arc::new(self.claim_named(id, "The simulator").await?))
    }

    async fn delete_created(&self) -> Result<Vec<DeviceInfo>, CrampetError> {
        self.delete_created_simulators().await
    }

    /// Succeeds if the device is already shut down, or on its way ("Shutting Down").
    async fn shutdown(&self, id: &DeviceId) -> Result<(), CrampetError> {
        let output = self.simctl_unchecked(&["shutdown", id.as_str()]).await?;
        tolerating(&output, "current state: Shut")
    }

    async fn install(&self, artifact: &Path, id: &DeviceId) -> Result<(), CrampetError> {
        let path = artifact.to_string_lossy();
        let call = Call {
            timeout: Some(Duration::from_secs(180)),
            ..Call::default()
        };
        let started = Instant::now();
        self.simctl_with(&["install", id.as_str(), &path], call)
            .await?;
        tracing::info!(udid = %id, elapsed_ms = elapsed_ms(started), "app installed");
        Ok(())
    }

    async fn uninstall(&self, app_id: &str, id: &DeviceId) -> Result<(), CrampetError> {
        self.simctl(&["uninstall", id.as_str(), app_id])
            .await
            .map(drop)
    }

    /// Relaunches the app if it's running. `environment` reaches the app through
    /// `SIMCTL_CHILD_`-prefixed variables.
    async fn launch(
        &self,
        app_id: &str,
        id: &DeviceId,
        arguments: &[String],
        environment: &HashMap<String, String>,
    ) -> Result<(), CrampetError> {
        let mut all = vec!["launch", "--terminate-running-process", id.as_str(), app_id];
        all.extend(arguments.iter().map(String::as_str));
        let call = Call {
            environment: environment
                .iter()
                .map(|(key, value)| (format!("SIMCTL_CHILD_{key}"), value.clone()))
                .collect(),
            ..Call::default()
        };
        let started = Instant::now();
        self.simctl_with(&all, call).await?;
        tracing::info!(
            udid = %id,
            bundle_id = app_id,
            elapsed_ms = elapsed_ms(started),
            "app launched"
        );
        Ok(())
    }

    /// Succeeds if the app isn't running.
    async fn terminate(&self, app_id: &str, id: &DeviceId) -> Result<(), CrampetError> {
        let output = self
            .simctl_unchecked(&["terminate", id.as_str(), app_id])
            .await?;
        tolerating(&output, "found nothing to terminate")
    }

    async fn open_url(&self, url: &str, id: &DeviceId) -> Result<(), CrampetError> {
        self.simctl(&["openurl", id.as_str(), url]).await.map(drop)
    }

    /// Through a temporary file: given `-`, simctl writes a file named `-` in its working
    /// directory rather than to stdout (Xcode 27, checked 2026-10-12).
    async fn screenshot(&self, id: &DeviceId) -> Result<Vec<u8>, CrampetError> {
        let file = std::env::temp_dir().join(format!(
            "crampet-screenshot-{}.png",
            uuid::Uuid::new_v4()
                .hyphenated()
                .encode_upper(&mut uuid::Uuid::encode_buffer())
        ));
        let path = file.to_string_lossy().into_owned();
        let taken = self
            .simctl(&["io", id.as_str(), "screenshot", "--type=png", &path])
            .await;
        let read = taken.and_then(|_| {
            std::fs::read(&file).map_err(|error| {
                CrampetError::new(
                    Code::ProcessFailed,
                    format!("simctl didn't write the screenshot of {id}: {error}"),
                )
            })
        });
        let _ = std::fs::remove_file(&file);
        read
    }

    async fn prepare(&self, id: &DeviceId, settings: &DeviceSettings) -> Result<(), CrampetError> {
        self.apply(id, settings).await
    }

    async fn set_permission(
        &self,
        permission: Permission,
        state: permission::State,
        app_id: &str,
        id: &DeviceId,
    ) -> Result<(), CrampetError> {
        self.set_privacy(permission, state, app_id, id).await
    }

    async fn start_video(
        &self,
        id: &DeviceId,
        file: &Path,
    ) -> Result<Box<dyn DeviceRecording>, CrampetError> {
        Ok(Box::new(self.record_video(id, file).await?))
    }

    async fn app_logs(
        &self,
        app_id: &str,
        id: &DeviceId,
        since: SystemTime,
    ) -> Result<Vec<LogLine>, CrampetError> {
        self.read_app_logs(app_id, id, since).await
    }

    async fn crash_reports(
        &self,
        app_id: &str,
        id: &DeviceId,
        since: SystemTime,
    ) -> Result<Vec<CrashReport>, CrampetError> {
        Ok(self.find_crash_reports(app_id, id, since))
    }

    async fn crash_report(
        &self,
        app_id: &str,
        id: &DeviceId,
        since: SystemTime,
    ) -> Result<Option<CrashReport>, CrampetError> {
        Ok(self.wait_for_crash_report(app_id, id, since).await)
    }
}

// simctl's vocabulary

/// Decodes `simctl list -j …`; a shape simctl changed is an internal error.
fn decode_simctl_list<T: DeserializeOwned>(json: &[u8]) -> Result<T, CrampetError> {
    serde_json::from_slice(json).map_err(|error| {
        CrampetError::new(
            Code::Internal,
            format!("Can't decode `simctl list -j` output: {error}"),
        )
    })
}

/// Decodes `simctl list -j devicetypes devices`, keeping iOS devices only.
pub(crate) fn devices_from_simctl_list(json: &[u8]) -> Result<Vec<DeviceInfo>, CrampetError> {
    let list: SimctlDeviceList = decode_simctl_list(json)?;
    let models: HashMap<String, String> = list
        .devicetypes
        .unwrap_or_default()
        .into_iter()
        .map(|kind| (kind.identifier, kind.name))
        .collect();
    let mut devices = Vec::new();
    for (identifier, listed) in list.devices {
        let Some(runtime) = Runtime::parse(&identifier).filter(|r| r.os_name == "iOS") else {
            continue;
        };
        for device in listed {
            let model = device
                .device_type_identifier
                .as_ref()
                .and_then(|identifier| models.get(identifier))
                .cloned();
            let mut info = DeviceInfo::new(
                DeviceId::new(device.udid),
                device.name,
                runtime.os_name.clone(),
                runtime.version.clone(),
                device_state(&device.state),
            );
            if let Some(model) = model {
                info.model = model;
            }
            info.is_available = device.is_available.unwrap_or(false);
            devices.push(info);
        }
    }
    Ok(devices)
}

/// The shape of `simctl list -j devicetypes devices`. Devices are keyed by runtime identifier,
/// sorted as Swift sorts the keys.
#[derive(Deserialize)]
struct SimctlDeviceList {
    devices: BTreeMap<String, Vec<SimctlDevice>>,
    devicetypes: Option<Vec<SimctlDeviceType>>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct SimctlDevice {
    udid: String,
    name: String,
    state: String,
    is_available: Option<bool>,
    device_type_identifier: Option<String>,
}

/// A device type: `iPhone 17` is `com.apple.CoreSimulator.SimDeviceType.iPhone-17`.
#[derive(Deserialize)]
pub(crate) struct SimctlDeviceType {
    pub(crate) name: String,
    pub(crate) identifier: String,
}

/// A simulator runtime, from its identifier.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Runtime {
    /// e.g. `iOS`, `watchOS`, `xrOS`.
    pub(crate) os_name: String,
    pub(crate) version: OsVersion,
}

impl Runtime {
    /// `com.apple.CoreSimulator.SimRuntime.iOS-27-0` → `iOS` 27.0; `None` when malformed.
    pub(crate) fn parse(identifier: &str) -> Option<Runtime> {
        let suffix = identifier.rsplit('.').next()?;
        let parts: Vec<&str> = suffix.split('-').filter(|p| !p.is_empty()).collect();
        let numbers: Vec<u64> = parts
            .iter()
            .skip(1)
            .filter_map(|part| part.parse::<i64>().ok().and_then(|n| u64::try_from(n).ok()))
            .collect();
        if parts.len() < 2 || numbers.len() != parts.len() - 1 {
            return None;
        }
        Some(Runtime {
            os_name: parts[0].to_owned(),
            version: OsVersion::new(numbers),
        })
    }
}

/// From simctl's state names: `Shutdown`, `Booted`, `Booting`, `Shutting Down`, …
pub(crate) fn device_state(simctl: &str) -> DeviceState {
    match simctl {
        "Booted" => DeviceState::Booted,
        "Booting" => DeviceState::Booting,
        "Shutdown" => DeviceState::Shutdown,
        "Shutting Down" => DeviceState::ShuttingDown,
        _ => DeviceState::Unknown,
    }
}

#[cfg(test)]
mod tests;
