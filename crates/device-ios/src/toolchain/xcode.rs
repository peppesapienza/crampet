use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::time::Duration;

use crampet_device::OsVersion;
use crampet_primitives::CrampetError;
use crampet_primitives::error::Code;
use crampet_processes::{ProcessCommand, ProcessRunning};

use super::{toolchain_missing, xcrun};

/// The selected Xcode (`xcode-select -p` / `DEVELOPER_DIR`), as reported by its tools.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct Xcode {
    /// e.g. `/Applications/Xcode.app/Contents/Developer`.
    pub developer_directory: PathBuf,
    /// Marketing version, e.g. `27.0`.
    pub version: String,
    /// Build version, e.g. `27A266a`. Keys the `CrampetDriver` build cache.
    pub build_version: String,
}

impl Xcode {
    /// The oldest Xcode Crampet supports: the driver and the fixture use Xcode 27's SDK.
    pub const MINIMUM_MAJOR_VERSION: u64 = 27;

    pub fn new(
        developer_directory: impl Into<PathBuf>,
        version: impl Into<String>,
        build_version: impl Into<String>,
    ) -> Self {
        Self {
            developer_directory: developer_directory.into(),
            version: version.into(),
            build_version: build_version.into(),
        }
    }

    /// `TOOLCHAIN_MISSING` when this Xcode is older than `MINIMUM_MAJOR_VERSION`.
    pub fn check_supported(&self) -> Result<(), CrampetError> {
        let major = OsVersion::parse(&self.version).and_then(|v| v.components.first().copied());
        if major.is_some_and(|major| major >= Self::MINIMUM_MAJOR_VERSION) {
            return Ok(());
        }
        Err(toolchain_missing(format!(
            "Xcode {} ({}) is too old: Crampet needs Xcode {} or later",
            self.version,
            self.build_version,
            Self::MINIMUM_MAJOR_VERSION
        )))
    }

    /// Asks `xcode-select -p` and `xcodebuild -version`. `TOOLCHAIN_MISSING` when either fails (no
    /// Xcode, or only the Command Line Tools selected).
    pub async fn current(runner: &dyn ProcessRunning) -> Result<Xcode, CrampetError> {
        let select = tool_output(
            runner,
            &ProcessCommand::new("/usr/bin/xcode-select", ["-p"]),
        )
        .await?;
        let developer_directory = PathBuf::from(select.trim());
        let version_text =
            tool_output(runner, &xcrun(["xcodebuild", "-version"], BTreeMap::new())).await?;
        let Some((version, build)) = Self::parse_version(&version_text) else {
            return Err(CrampetError::new(
                Code::ToolchainMissing,
                format!("Unexpected `xcodebuild -version` output: {version_text}"),
            ));
        };
        Ok(Xcode::new(developer_directory, version, build))
    }

    /// Parses `Xcode 27.0\nBuild version 27A266a`.
    pub(crate) fn parse_version(output: &str) -> Option<(String, String)> {
        let mut version = None;
        let mut build = None;
        for line in output.lines() {
            if let Some(rest) = line.strip_prefix("Xcode ") {
                version = Some(rest.trim().to_owned());
            } else if let Some(rest) = line.strip_prefix("Build version ") {
                build = Some(rest.trim().to_owned());
            }
        }
        match (version, build) {
            (Some(version), Some(build)) if !version.is_empty() && !build.is_empty() => {
                Some((version, build))
            }
            _ => None,
        }
    }

    /// The app that shows simulators: `DeviceHub.app` (Xcode 27+, in `<Xcode.app>/Contents/
    /// Applications`), else `Simulator.app` (in the developer directory); `None` if neither
    /// exists.
    pub fn device_viewer_app(&self, file_exists: impl Fn(&Path) -> bool) -> Option<PathBuf> {
        let contents = self
            .developer_directory
            .parent()
            .unwrap_or(&self.developer_directory);
        [
            contents.join("Applications/DeviceHub.app"),
            self.developer_directory.join("Applications/Simulator.app"),
        ]
        .into_iter()
        .find(|candidate| file_exists(candidate))
    }
}

async fn tool_output(
    runner: &dyn ProcessRunning,
    command: &ProcessCommand,
) -> Result<String, CrampetError> {
    match runner
        .run(command, Some(Duration::from_secs(30)), true)
        .await
    {
        Ok(output) => Ok(output.stdout_text()),
        Err(error) if error.code == Code::ProcessFailed => Err(toolchain_missing(error.message)),
        Err(error) => Err(error),
    }
}
