//! `LifecycleRelauncher`.

use crate::support;

use std::collections::HashMap;
use std::path::Path;
use std::sync::{Arc, Mutex};
use std::time::SystemTime;

use async_trait::async_trait;
use crampet_agent_tools::{AppRelauncher, LifecycleRelauncher};
use crampet_device::{
    BootedDevice, CrashReport, DeviceId, DeviceInfo, DeviceLifecycle, DeviceRecording,
    DeviceSettings, DeviceSpec, HeldDevices, LogLine,
};
use crampet_primitives::error::Code;
use crampet_primitives::{CrampetError, Permission, permission};
use support::lock;

#[tokio::test]
async fn relaunches_with_the_runs_arguments_reinstalling_to_clear_state() {
    let launch = r#"launch com.example.app ["-skipLogin"] {"MODE": "test"}"#;
    for (name, clear_state, expected) in [
        ("as it is", false, vec![launch]),
        (
            "clean",
            true,
            vec![
                "uninstall com.example.app",
                "install /builds/App.app",
                launch,
            ],
        ),
    ] {
        // Given a relauncher with launch arguments and environment
        let lifecycle = Arc::new(RecordingLifecycle::default());
        let relauncher = LifecycleRelauncher::new(
            lifecycle.clone(),
            DeviceId::new("sim"),
            "com.example.app",
            "/builds/App.app",
            vec!["-skipLogin".into()],
            HashMap::from([("MODE".into(), "test".into())]),
        );

        // When the app is relaunched
        relauncher.relaunch(clear_state).await.unwrap();

        // Then the device is asked for these, in order
        assert_eq!(lifecycle.calls(), expected, "{name}");
    }
}

/// A `DeviceLifecycle` that records the calls the relauncher makes and fails any other.
#[derive(Debug, Default)]
struct RecordingLifecycle {
    log: Mutex<Vec<String>>,
}

impl RecordingLifecycle {
    fn calls(&self) -> Vec<String> {
        lock(&self.log).clone()
    }
}

fn unused() -> CrampetError {
    CrampetError::new(Code::Internal, "Not used by a relaunch")
}

#[async_trait]
impl DeviceLifecycle for RecordingLifecycle {
    async fn install(&self, artifact: &Path, _id: &DeviceId) -> Result<(), CrampetError> {
        lock(&self.log).push(format!("install {}", artifact.display()));
        Ok(())
    }

    async fn uninstall(&self, app_id: &str, _id: &DeviceId) -> Result<(), CrampetError> {
        lock(&self.log).push(format!("uninstall {app_id}"));
        Ok(())
    }

    async fn launch(
        &self,
        app_id: &str,
        _id: &DeviceId,
        arguments: &[String],
        environment: &HashMap<String, String>,
    ) -> Result<(), CrampetError> {
        lock(&self.log).push(format!("launch {app_id} {arguments:?} {environment:?}"));
        Ok(())
    }

    async fn list(&self) -> Result<Vec<DeviceInfo>, CrampetError> {
        Err(unused())
    }

    async fn boot(
        &self,
        _spec: &DeviceSpec,
        _held: &dyn HeldDevices,
    ) -> Result<BootedDevice, CrampetError> {
        Err(unused())
    }

    async fn claim(
        &self,
        _: &DeviceId,
    ) -> Result<Arc<dyn crampet_device::DeviceClaim>, CrampetError> {
        Ok(Arc::new(()))
    }

    async fn delete_created(&self) -> Result<Vec<DeviceInfo>, CrampetError> {
        Err(unused())
    }

    async fn shutdown(&self, _id: &DeviceId) -> Result<(), CrampetError> {
        Err(unused())
    }

    async fn terminate(&self, _app_id: &str, _id: &DeviceId) -> Result<(), CrampetError> {
        Err(unused())
    }

    async fn open_url(&self, _url: &str, _id: &DeviceId) -> Result<(), CrampetError> {
        Err(unused())
    }

    async fn screenshot(&self, _id: &DeviceId) -> Result<Vec<u8>, CrampetError> {
        Err(unused())
    }

    async fn prepare(
        &self,
        _id: &DeviceId,
        _settings: &DeviceSettings,
    ) -> Result<(), CrampetError> {
        Err(unused())
    }

    async fn set_permission(
        &self,
        _permission: Permission,
        _state: permission::State,
        _app_id: &str,
        _id: &DeviceId,
    ) -> Result<(), CrampetError> {
        Err(unused())
    }

    async fn start_video(
        &self,
        _id: &DeviceId,
        _file: &Path,
    ) -> Result<Box<dyn DeviceRecording>, CrampetError> {
        Err(unused())
    }

    async fn app_logs(
        &self,
        _app_id: &str,
        _id: &DeviceId,
        _since: SystemTime,
    ) -> Result<Vec<LogLine>, CrampetError> {
        Err(unused())
    }

    async fn crash_reports(
        &self,
        _app_id: &str,
        _id: &DeviceId,
        _since: SystemTime,
    ) -> Result<Vec<CrashReport>, CrampetError> {
        Err(unused())
    }

    async fn crash_report(
        &self,
        _app_id: &str,
        _id: &DeviceId,
        _since: SystemTime,
    ) -> Result<Option<CrashReport>, CrampetError> {
        Err(unused())
    }
}
