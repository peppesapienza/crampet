//! Xcode's tools: `xcrun`, `xcodebuild` and how they fail.

mod project_reader;
mod xcode;

use std::collections::BTreeMap;
use std::path::Path;
use std::time::Duration;

use crampet_primitives::error::Code;
use crampet_primitives::{CrampetError, MODEL_KEY_VARIABLES};
use crampet_processes::{ProcessCommand, ProcessOutput, ProcessRunning};
use crampet_projects::config::Container;

pub use project_reader::XcodebuildProjectReader;
pub use xcode::Xcode;

/// `xcrun <arguments>`, so tools follow `xcode-select` / `DEVELOPER_DIR`.
pub fn xcrun<S: Into<String>>(
    arguments: impl IntoIterator<Item = S>,
    environment: BTreeMap<String, String>,
) -> ProcessCommand {
    let mut command = ProcessCommand::new("/usr/bin/xcrun", arguments);
    command.environment = environment;
    command
}

/// `xcrun <arguments>` for an `xcodebuild`, which never inherits a model provider's key: it
/// writes its environment into build records (#390).
pub(crate) fn xcodebuild_command(
    arguments: impl IntoIterator<Item = String>,
    environment: BTreeMap<String, String>,
) -> ProcessCommand {
    let mut command = xcrun(
        std::iter::once("xcodebuild".to_owned()).chain(arguments),
        environment,
    );
    command.withheld_variables = &MODEL_KEY_VARIABLES;
    command
}

/// Runs `xcrun xcodebuild <arguments>` to its end.
///
/// `TOOLCHAIN_MISSING` when there's no usable Xcode (only the Command Line Tools, or none),
/// whatever `check` says; otherwise what `run` fails with.
pub(crate) async fn xcodebuild(
    runner: &dyn ProcessRunning,
    arguments: Vec<String>,
    timeout: Option<Duration>,
    check: bool,
) -> Result<ProcessOutput, CrampetError> {
    let command = xcodebuild_command(arguments, BTreeMap::new());
    let output = runner.run(&command, timeout, false).await?;
    if !output.succeeded() {
        let failure = output.failure();
        if is_missing_xcode(&failure.message) {
            return Err(toolchain_missing(failure.message));
        }
        if check {
            return Err(failure);
        }
    }
    Ok(output)
}

/// Writes the whole output of a failed `xcodebuild` build of `subject` to `log`, and returns
/// `BUILD_FAILED` with the log's path in the hint.
#[track_caller]
pub(crate) fn build_failure(output: &ProcessOutput, subject: &str, log: &Path) -> CrampetError {
    let mut all = output.stdout.clone();
    all.extend_from_slice(&output.stderr);
    let _ = std::fs::write(log, all);
    CrampetError::new(
        Code::BuildFailed,
        format!("Building {subject} failed: {}", output.failure().message),
    )
    .with_hint(format!("Full log: {}", log.display()))
}

/// Whether a failed `xcrun xcodebuild` says there's no usable Xcode.
fn is_missing_xcode(message: &str) -> bool {
    message.contains("requires Xcode")
        || message.contains("unable to find utility")
        || message.contains("active developer directory")
}

/// `TOOLCHAIN_MISSING`: no Xcode, only the Command Line Tools selected, or an old Xcode.
#[track_caller]
pub(crate) fn toolchain_missing(message: impl Into<String>) -> CrampetError {
    CrampetError::new(Code::ToolchainMissing, message).with_hint(format!(
        "Install Xcode {} or later and select it with \
         `sudo xcode-select -s /Applications/Xcode.app`.",
        Xcode::MINIMUM_MAJOR_VERSION
    ))
}

/// `-project <path>` or `-workspace <path>`, resolved against the repository root.
pub(crate) fn container_arguments(container: &Container, root: &Path) -> Vec<String> {
    let flag = match container {
        Container::Project(_) => "-project",
        Container::Workspace(_) => "-workspace",
    };
    vec![
        flag.to_owned(),
        root.join(container.path()).to_string_lossy().into_owned(),
    ]
}

/// The last `max_length` bytes as trimmed UTF-8 text, for error messages.
pub(crate) fn tail_text(bytes: &[u8], max_length: usize) -> String {
    String::from_utf8_lossy(&bytes[bytes.len().saturating_sub(max_length)..])
        .trim()
        .to_owned()
}

#[cfg(test)]
pub(crate) mod tests;
