use std::path::Path;

use crampet_device::DeviceInfo;
use crampet_device_ios::available;
use crampet_primitives::{CrampetError, Platform};

use crate::Engine;
use crate::machine_settings::MachineSettings;

impl Engine {
    /// The simulators a run can pick, for the app's device picker: those that can boot, whatever
    /// their state. `crampet.yaml`'s pinned model is used when a run names none. Fails with
    /// `DEVICE_NOT_FOUND` when there is none, with how to get one.
    pub async fn simulators(&self) -> Result<Vec<DeviceInfo>, CrampetError> {
        available(self.adapters().on(Platform::Ios)?.devices.as_ref()).await
    }

    /// Deletes the simulators runs created because none of a project's model and OS existed
    /// (#199), and returns them: `crampet doctor --clean`. `DEVICE_UNAVAILABLE` when a session has
    /// one, after deleting the others.
    pub async fn delete_created_simulators(&self) -> Result<Vec<DeviceInfo>, CrampetError> {
        self.adapters()
            .on(Platform::Ios)?
            .devices
            .delete_created()
            .await
    }

    /// Whether the app's runs and the CLI's commands leave their driver for the next one
    /// (`RunRequest::keeps_driver`, ADR-0019 and ADR-0020): a setting of this machine's, on unless
    /// turned off. `STORAGE_FAILED` when the settings can't be read.
    pub fn keeps_simulator_ready(&self) -> Result<bool, CrampetError> {
        let settings = MachineSettings::read(&self.configuration().settings())?;
        Ok(settings.keep_simulator_ready.unwrap_or(true))
    }

    /// Turning it off has the kept drivers stop, the background service's too, without waiting for
    /// them; a run under way stops its own at its end. Needs a Tokio runtime. `STORAGE_FAILED` when
    /// the settings can't be written.
    pub fn set_keeps_simulator_ready(&self, keeps: bool) -> Result<(), CrampetError> {
        MachineSettings::update(&self.configuration().settings(), |settings| {
            settings.keep_simulator_ready = (!keeps).then_some(false);
        })?;
        if !keeps {
            self.kept_drivers().let_go(None);
            // Nothing here depends on how that goes: an unused driver stops by itself in the end.
            let engine = self.clone();
            tokio::spawn(async move { engine.stop_background().await });
        }
        Ok(())
    }

    /// Has the drivers kept for the runs of the checkout at `folder` stop, without waiting for
    /// them, as when its window closes; a run under way stops its own at its end. Needs a Tokio
    /// runtime.
    pub fn release_simulators(&self, folder: &Path) {
        self.kept_drivers().let_go(Some(folder));
    }
}
