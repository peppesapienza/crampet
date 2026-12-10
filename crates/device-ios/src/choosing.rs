//! `DeviceInfo+Choosing.swift`: which simulator a project pins, and what to say when there's none.
//! Built on every host: Engine pins and lists simulators through whichever lifecycle it has.

use std::collections::BTreeSet;

use crampet_device::{DeviceInfo, DeviceLifecycle, OsVersion};
use crampet_primitives::CrampetError;
use crampet_primitives::error::Code;

/// The available simulator a project pins (D49): the `model`, or by default the newest iPhone
/// (the latest generation's base model, `iPhone 18` before `iPhone 18 Pro`), on the newest iOS
/// it's available with. Unlike `DeviceSpec::select`, a booted one isn't preferred: a pin mustn't
/// depend on what happens to be running.
pub fn newest<'a>(devices: &'a [DeviceInfo], model: Option<&str>) -> Option<&'a DeviceInfo> {
    devices
        .iter()
        .filter(|device| {
            device.is_available
                && model.map_or_else(|| device.model.starts_with("iPhone"), |m| device.model == m)
        })
        .min_by(|lhs, rhs| {
            rhs.os_version.cmp(&lhs.os_version).then_with(|| {
                (-generation(lhs), lhs.model.chars().count(), &lhs.model).cmp(&(
                    -generation(rhs),
                    rhs.model.chars().count(),
                    &rhs.model,
                ))
            })
        })
}

/// The number in `iPhone 17 Pro` or `iPhone 16e`; 0 for a model without one (`iPhone Air`).
fn generation(device: &DeviceInfo) -> i64 {
    let digits: String = device
        .model
        .chars()
        .skip("iPhone ".len())
        .take_while(char::is_ascii_digit)
        .collect();
    digits.parse().unwrap_or(0)
}

/// The `DEVICE_NOT_FOUND` hint: the available simulators, or how to get one.
pub fn available_hint(devices: &[DeviceInfo]) -> String {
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
pub(crate) fn install_hint(os_version: Option<&OsVersion>) -> String {
    let build = os_version.map_or_else(String::new, |v| format!(" -buildVersion {v}"));
    format!(
        "Install an iOS runtime in Xcode › Settings › Components, or with \
         `xcodebuild -downloadPlatform iOS{build}`."
    )
}

/// The simulators that can boot, whatever their state. `DEVICE_NOT_FOUND` when there's none,
/// with how to get one.
pub async fn available(lifecycle: &dyn DeviceLifecycle) -> Result<Vec<DeviceInfo>, CrampetError> {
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
