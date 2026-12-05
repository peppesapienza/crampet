//! `Engine+Devices.swift`, and the simulator choosing of `DeviceInfo+Choosing.swift`, which the
//! Swift build keeps in `DeviceIOS`. Engine needs it before `crampet-device-ios` (#297) exists; it
//! moves there, or to Device, when that lands.

use std::collections::BTreeSet;

use crampet_device::{DeviceInfo, DeviceLifecycle, OsVersion};
use crampet_primitives::error::Code;
use crampet_primitives::{CrampetError, Platform};

use crate::Engine;

impl Engine {
    /// The simulators a run can pick, for the app's device picker: those that can boot, whatever
    /// their state. `crampet.yaml`'s pinned model is used when a run names none. Fails with
    /// `DEVICE_NOT_FOUND` when there is none, with how to get one.
    pub async fn simulators(&self) -> Result<Vec<DeviceInfo>, CrampetError> {
        available(self.adapters().on(Platform::Ios)?.devices.as_ref()).await
    }

    /// Deletes the simulators runs created because none of a project's model and OS existed
    /// (#199), and returns them: `crampet doctor --clean`.
    pub async fn delete_created_simulators(&self) -> Result<Vec<DeviceInfo>, CrampetError> {
        self.adapters()
            .on(Platform::Ios)?
            .devices
            .delete_created()
            .await
    }
}

/// The simulators that can boot, whatever their state. `DEVICE_NOT_FOUND` when there's none, with
/// how to get one.
pub(crate) async fn available(
    lifecycle: &dyn DeviceLifecycle,
) -> Result<Vec<DeviceInfo>, CrampetError> {
    let devices: Vec<DeviceInfo> = lifecycle
        .list()
        .await?
        .into_iter()
        .filter(|device| device.is_available)
        .collect();
    if devices.is_empty() {
        return Err(
            CrampetError::new(Code::DeviceNotFound, "No iOS simulator is available")
                .with_hint(available_hint(&devices)),
        );
    }
    Ok(devices)
}

/// The available simulator a project pins (D49): the `model`, or by default the newest iPhone
/// (the latest generation's base model, `iPhone 18` before `iPhone 18 Pro`), on the newest iOS
/// it's available with. Unlike `DeviceSpec::select`, a booted one isn't preferred: a pin mustn't
/// depend on what happens to be running.
pub(crate) fn newest<'a>(devices: &'a [DeviceInfo], model: Option<&str>) -> Option<&'a DeviceInfo> {
    devices
        .iter()
        .filter(|device| {
            device.is_available
                && model.map_or_else(|| device.model.starts_with("iPhone"), |m| device.model == m)
        })
        .min_by(|a, b| {
            b.os_version
                .cmp(&a.os_version)
                .then_with(|| generation(b).cmp(&generation(a)))
                .then_with(|| a.model.chars().count().cmp(&b.model.chars().count()))
                .then_with(|| a.model.cmp(&b.model))
        })
}

/// The number in `iPhone 17 Pro` or `iPhone 16e`; 0 for a model without one (`iPhone Air`).
fn generation(device: &DeviceInfo) -> u64 {
    let digits: String = device
        .model
        .chars()
        .skip("iPhone ".chars().count())
        .take_while(char::is_ascii_digit)
        .collect();
    digits.parse().unwrap_or(0)
}

/// The `DEVICE_NOT_FOUND` hint: the available simulators, or how to get one.
pub(crate) fn available_hint(devices: &[DeviceInfo]) -> String {
    let names: BTreeSet<String> = devices
        .iter()
        .filter(|device| device.is_available)
        .map(|device| format!("{} ({} {})", device.name, device.os_name, device.os_version))
        .collect();
    if names.is_empty() {
        return install_hint(None);
    }
    format!(
        "Available: {}",
        names.into_iter().collect::<Vec<_>>().join(", ")
    )
}

/// How to install the iOS runtime `os_version` names, or any.
fn install_hint(os_version: Option<&OsVersion>) -> String {
    let build = os_version.map_or_else(String::new, |v| format!(" -buildVersion {v}"));
    format!(
        "Install an iOS runtime in Xcode › Settings › Components, or with \
         `xcodebuild -downloadPlatform iOS{build}`."
    )
}
