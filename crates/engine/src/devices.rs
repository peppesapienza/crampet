//! `Engine+Devices.swift`.

use crampet_device::DeviceInfo;
use crampet_device_ios::available;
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
