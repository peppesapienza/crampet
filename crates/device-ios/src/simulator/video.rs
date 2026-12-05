use std::path::{Path, PathBuf};
use std::time::Duration;

use async_trait::async_trait;
use crampet_device::{DeviceId, DeviceRecording};
use crampet_primitives::error::Code;
use crampet_primitives::{CrampetError, SecretRedaction};
use crampet_processes::RunningProcess;

use super::SimctlLifecycle;
use crate::toolchain::xcrun;

impl SimctlLifecycle {
    /// `simctl io recordVideo` (H.264), returning once simctl reports "Recording started".
    pub async fn record_video(
        &self,
        id: &DeviceId,
        file: &Path,
    ) -> Result<VideoRecording, CrampetError> {
        let log = std::env::temp_dir().join(format!(
            "crampet-recordVideo-{}.log",
            uuid::Uuid::new_v4()
                .hyphenated()
                .encode_upper(&mut uuid::Uuid::encode_buffer())
        ));
        let command = xcrun(
            [
                "simctl",
                "io",
                id.as_str(),
                "recordVideo",
                "--codec=h264",
                "--force",
                &file.to_string_lossy(),
            ],
            std::collections::BTreeMap::new(),
        );
        let process = self
            .runner
            .start(&command, Some(&log), &SecretRedaction::none())?;
        let recording = VideoRecording {
            file: file.to_path_buf(),
            process,
            log,
        };
        recording.wait_until_started(self.timeout).await?;
        Ok(recording)
    }
}

/// A `simctl io recordVideo` child; SIGINT stops it and finalises the file.
pub struct VideoRecording {
    file: PathBuf,
    process: Box<dyn RunningProcess>,
    /// simctl's output, where it says when recording starts and where it wrote the file.
    log: PathBuf,
}

impl std::fmt::Debug for VideoRecording {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("VideoRecording")
            .field("file", &self.file)
            .field("pid", &self.process.pid())
            .finish_non_exhaustive()
    }
}

impl VideoRecording {
    async fn wait_until_started(&self, timeout: Duration) -> Result<(), CrampetError> {
        let deadline = tokio::time::Instant::now() + timeout;
        while !self.output().contains("Recording started") {
            if !self.process.is_running() {
                let message = format!("simctl recordVideo failed: {}", self.output());
                let _ = std::fs::remove_file(&self.log);
                return Err(CrampetError::new(Code::ProcessFailed, message));
            }
            if tokio::time::Instant::now() >= deadline {
                self.process.kill();
                let _ = std::fs::remove_file(&self.log);
                return Err(CrampetError::new(
                    Code::Timeout,
                    format!(
                        "simctl recordVideo didn't start in {}",
                        crate::swift_duration(timeout)
                    ),
                ));
            }
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
        Ok(())
    }

    fn output(&self) -> String {
        std::fs::read_to_string(&self.log)
            .map_or_else(|_| String::new(), |text| text.trim().to_owned())
    }

    async fn finish(&self) -> Result<(), CrampetError> {
        self.process.interrupt();
        if self
            .process
            .wait_for_exit_timeout(Duration::from_secs(30))
            .await
            .is_none()
        {
            self.process.kill();
            let name = self
                .file
                .file_name()
                .map_or_else(String::new, |n| n.to_string_lossy().into_owned());
            return Err(CrampetError::new(
                Code::Timeout,
                format!("simctl didn't finish writing {name} in 30 s"),
            ));
        }
        let size = std::fs::metadata(&self.file).map_or(0, |m| m.len());
        if size == 0 {
            return Err(CrampetError::new(
                Code::ProcessFailed,
                format!("simctl recordVideo wrote no video: {}", self.output()),
            ));
        }
        Ok(())
    }
}

#[async_trait]
impl DeviceRecording for VideoRecording {
    fn file(&self) -> &Path {
        &self.file
    }

    async fn stop(&self) -> Result<(), CrampetError> {
        let result = self.finish().await;
        let _ = std::fs::remove_file(&self.log);
        result
    }
}
