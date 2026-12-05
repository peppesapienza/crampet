use std::path::Path;
use std::sync::Arc;
use std::time::Duration;

use async_trait::async_trait;
use crampet_primitives::CrampetError;
use crampet_primitives::error::Code;
use crampet_processes::{ProcessRunner, ProcessRunning};
use crampet_projects::config::Container;
use crampet_projects::{XcodeApp, XcodeProjectReader};
use serde::Deserialize;
use serde::de::DeserializeOwned;

use super::{container_arguments, tail_text, xcodebuild};

/// The `XcodeProjectReader` port on `xcodebuild`: `-list -json` for a container's schemes and
/// `-showBuildSettings -json` for the apps a scheme builds. Both load the project as Xcode does
/// and may resolve Swift packages first, hence the generous timeout.
#[derive(Debug, Clone)]
pub struct XcodebuildProjectReader {
    runner: Arc<dyn ProcessRunning>,
    pub timeout: Duration,
}

impl Default for XcodebuildProjectReader {
    fn default() -> Self {
        Self::new(ProcessRunner::default())
    }
}

impl XcodebuildProjectReader {
    pub fn new(runner: impl ProcessRunning + 'static) -> Self {
        Self {
            runner: Arc::new(runner),
            timeout: Duration::from_secs(300),
        }
    }

    /// Runs `xcodebuild <arguments>` and decodes its JSON output; `subject` names what was asked
    /// about, for the error.
    async fn xcodebuild<T: DeserializeOwned>(
        &self,
        arguments: Vec<String>,
        subject: &str,
    ) -> Result<T, CrampetError> {
        let first = arguments[0].clone();
        let output = xcodebuild(self.runner.as_ref(), arguments, Some(self.timeout), true)
            .await?
            .stdout;
        serde_json::from_slice(&output).map_err(|_| {
            CrampetError::new(
                Code::ProcessFailed,
                format!(
                    "Unexpected `xcodebuild {first}` output for {subject}: {}",
                    tail_text(&output, 500)
                ),
            )
        })
    }
}

#[async_trait]
impl XcodeProjectReader for XcodebuildProjectReader {
    async fn schemes(
        &self,
        container: &Container,
        root: &Path,
    ) -> Result<Vec<String>, CrampetError> {
        let mut arguments = strings(&["-list", "-json"]);
        arguments.extend(container_arguments(container, root));
        let list: SchemeList = self
            .xcodebuild(arguments, &format!("`{}`", container.path()))
            .await?;
        Ok(list.schemes())
    }

    async fn apps(
        &self,
        scheme: &str,
        container: &Container,
        root: &Path,
    ) -> Result<Vec<XcodeApp>, CrampetError> {
        // The simulator SDK, so a multiplatform target reports its iOS settings; no
        // `-configuration`, so it's the one the scheme's Run action uses. `-list` already
        // resolved the packages.
        let mut arguments = strings(&[
            "-showBuildSettings",
            "-json",
            "-sdk",
            "iphonesimulator",
            "-skipPackageUpdates",
            "-scheme",
            scheme,
        ]);
        arguments.extend(container_arguments(container, root));
        let targets: Vec<TargetSettings> = self
            .xcodebuild(arguments, &format!("scheme `{scheme}`"))
            .await?;
        Ok(targets
            .into_iter()
            .filter_map(TargetSettings::app)
            .collect())
    }
}

fn strings(values: &[&str]) -> Vec<String> {
    values.iter().map(|&value| value.to_owned()).collect()
}

/// `xcodebuild -list -json`: `{ "project": { "schemes": […] } }`, or `"workspace"` for a
/// workspace.
#[derive(Deserialize)]
struct SchemeList {
    project: Option<SchemeContainer>,
    workspace: Option<SchemeContainer>,
}

#[derive(Deserialize)]
struct SchemeContainer {
    schemes: Option<Vec<String>>,
}

impl SchemeList {
    fn schemes(self) -> Vec<String> {
        self.workspace
            .or(self.project)
            .and_then(|container| container.schemes)
            .unwrap_or_default()
    }
}

/// An entry of `xcodebuild -showBuildSettings -json`: a target the scheme builds and the settings
/// that tell an iOS app.
#[derive(Deserialize)]
struct TargetSettings {
    target: String,
    #[serde(rename = "buildSettings")]
    build_settings: Settings,
}

#[derive(Deserialize)]
struct Settings {
    #[serde(rename = "PRODUCT_TYPE")]
    product_type: Option<String>,
    #[serde(rename = "PRODUCT_BUNDLE_IDENTIFIER")]
    bundle_id: Option<String>,
    #[serde(rename = "SUPPORTED_PLATFORMS")]
    supported_platforms: Option<String>,
    #[serde(rename = "CONFIGURATION")]
    configuration: Option<String>,
}

impl TargetSettings {
    /// An app for the iOS simulator, or `None` for any other product (a framework, a test
    /// bundle, an extension, a macOS app) or one missing a setting.
    fn app(self) -> Option<XcodeApp> {
        let settings = self.build_settings;
        let is_app = settings.product_type.as_deref() == Some("com.apple.product-type.application");
        let simulator = settings
            .supported_platforms
            .is_some_and(|platforms| platforms.split(' ').any(|p| p == "iphonesimulator"));
        let bundle_id = settings.bundle_id.filter(|id| !id.is_empty())?;
        let configuration = settings.configuration.filter(|c| !c.is_empty())?;
        (is_app && simulator).then_some(XcodeApp {
            target: self.target,
            bundle_id,
            configuration,
        })
    }
}
