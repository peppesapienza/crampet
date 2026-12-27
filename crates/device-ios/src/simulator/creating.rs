//! The simulators Crampet creates when none of a project's model and OS exists (D66), and
//! removing them again (`crampet doctor --clean`).

use crampet_device::{DeviceId, DeviceInfo, DeviceLifecycle, DeviceState, OsVersion};
use crampet_primitives::CrampetError;
use crampet_primitives::error::Code;
use serde::Deserialize;

use super::{Runtime, SimctlDeviceType, SimctlLifecycle, decode_simctl_list};
use crate::choosing::install_hint;

impl SimctlLifecycle {
    /// Creates a simulator of `model` on the newest installed iOS runtime that matches
    /// `os_version` and can run it; `is_reduced`, one to go without services. `DEVICE_NOT_FOUND`
    /// when no matching runtime is installed (Crampet doesn't download one) or none of them runs
    /// the model.
    pub(super) async fn create(
        &self,
        model: &str,
        os_version: Option<&OsVersion>,
        is_reduced: bool,
    ) -> Result<DeviceInfo, CrampetError> {
        let list: SimctlRuntimeList =
            decode_simctl_list(&self.simctl(&["list", "-j", "runtimes"]).await?.stdout)?;
        let mut runtimes: Vec<(OsVersion, ListedRuntime)> = list
            .runtimes
            .into_iter()
            .filter_map(|listed| {
                let runtime = Runtime::parse(&listed.identifier)?;
                let usable = runtime.os_name == "iOS"
                    && listed.is_available.unwrap_or(false)
                    && os_version.is_none_or(|v| runtime.version.matches(v));
                // The identifier's version, as `list()` reads a device's: `version` can name a
                // patch.
                usable.then_some((runtime.version, listed))
            })
            .collect();
        // Stable, newest first, as Swift's `sorted(by: >)` keeps equal ones in order.
        runtimes.sort_by(|lhs, rhs| rhs.0.cmp(&lhs.0));
        let os = os_version.map_or_else(|| "iOS".to_owned(), |v| format!("iOS {v}"));
        let Some((_, newest)) = runtimes.first() else {
            return Err(CrampetError::new(
                Code::DeviceNotFound,
                format!("No {os} simulator runtime is installed"),
            )
            .with_hint(install_hint(os_version)));
        };
        for (version, runtime) in &runtimes {
            let Some(kind) = runtime
                .supported_device_types
                .iter()
                .flatten()
                .find(|kind| kind.name == model)
            else {
                continue;
            };
            let name = if is_reduced {
                reduced_name(model, version)
            } else {
                created_name(model, version)
            };
            let output = self
                .simctl(&["create", &name, &kind.identifier, &runtime.identifier])
                .await?;
            let mut info = DeviceInfo::new(
                DeviceId::new(output.stdout_text().trim()),
                name,
                "iOS",
                version.clone(),
                DeviceState::Shutdown,
            );
            model.clone_into(&mut info.model);
            return Ok(info);
        }
        let models: Vec<&str> = newest
            .supported_device_types
            .iter()
            .flatten()
            .map(|kind| kind.name.as_str())
            .collect();
        Err(CrampetError::new(
            Code::DeviceNotFound,
            format!("Xcode has no \"{model}\" simulator for {os}"),
        )
        .with_hint(format!("Models: {}", models.join(", "))))
    }

    pub(super) async fn delete_created_simulators(&self) -> Result<Vec<DeviceInfo>, CrampetError> {
        let mut deleted = Vec::new();
        let mut in_use = None;
        for device in self.list().await?.into_iter().filter(is_created) {
            let _claim = match self.claim_named(&device.id, &device.name).await {
                Ok(claim) => claim,
                Err(error) if error.code == Code::DeviceUnavailable => {
                    in_use = Some(error);
                    continue;
                }
                Err(error) => return Err(error),
            };
            if device.state != DeviceState::Shutdown {
                self.shutdown(&device.id).await?;
            }
            self.simctl(&["delete", device.id.as_str()]).await?;
            deleted.push(device);
        }
        in_use.map_or(Ok(deleted), Err)
    }
}

/// `Crampet iPhone 18 (iOS 27.0)`: how `delete_created` tells the simulators Crampet created from
/// the user's own, and from others named `Crampet …`.
fn created_name(model: &str, os_version: &OsVersion) -> String {
    format!("Crampet {model} (iOS {os_version})")
}

/// One made to go without some services (D84): the projects that do share it, and it's set for
/// each as it boots.
fn reduced_name(model: &str, os_version: &OsVersion) -> String {
    format!("Crampet {model} (iOS {os_version}, fewer services)")
}

pub(super) fn is_reduced(device: &DeviceInfo) -> bool {
    device.name == reduced_name(&device.model, &device.os_version)
}

fn is_created(device: &DeviceInfo) -> bool {
    is_reduced(device) || device.name == created_name(&device.model, &device.os_version)
}

/// The shape of `simctl list -j runtimes`.
#[derive(Deserialize)]
struct SimctlRuntimeList {
    runtimes: Vec<ListedRuntime>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct ListedRuntime {
    identifier: String,
    is_available: Option<bool>,
    supported_device_types: Option<Vec<SimctlDeviceType>>,
}
