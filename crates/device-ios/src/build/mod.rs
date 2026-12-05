//! `XcodeBuildStrategy`: Projects' `BuildStrategy` port on `xcodebuild`, with the per-checkout
//! `DerivedData` it keeps.

mod architecture;
mod checkout;
mod pruning;

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, SystemTime};

use async_trait::async_trait;
use crampet_primitives::error::Code;
use crampet_primitives::{CrampetError, ProjectId};
use crampet_processes::{ProcessRunner, ProcessRunning};
use crampet_projects::{AppTarget, Build, BuildStrategy};

use crate::files::{blocking, content_hash, short_hex, with_exclusive_lock};
use crate::toolchain::{build_failure, container_arguments, xcodebuild};

pub(crate) use architecture::Architecture;
pub(crate) use checkout::{Checkout, uuid_text};

/// The `BuildStrategy` port on `xcodebuild`: builds an iOS target for the simulator, unsigned,
/// and leaves knowing what changed to Xcode's incremental build (D47).
///
/// Each checkout of a project builds into its own `DerivedData` under `<builds_root>/<project>/`,
/// kept between builds, so a build with nothing to do takes about a second. A lock serialises
/// builds of one checkout across processes (the app and the CLI), since Xcode can't share a
/// build database. A build hands out a copy of the `.app` (D48), and its fingerprint is a hash of
/// that copy.
#[derive(Debug, Clone)]
pub struct XcodeBuildStrategy {
    pub builds_root: PathBuf,
    runner: Arc<dyn ProcessRunning>,
    /// How long one build may take: an hour covers a large app's clean build.
    pub timeout: Duration,
}

impl Default for XcodeBuildStrategy {
    fn default() -> Self {
        Self::new(Self::default_builds_root(), ProcessRunner::default())
    }
}

impl XcodeBuildStrategy {
    /// How long a copy of an app, which a build hands out, is kept for the caller to install.
    pub(crate) const APPS_KEPT_FOR: Duration = Duration::from_hours(24);

    /// How long a checkout that still exists may go unbuilt before its `DerivedData` is removed.
    pub(crate) const PRUNE_AFTER: Duration = Duration::from_hours(30 * 24);

    pub fn new(builds_root: impl Into<PathBuf>, runner: impl ProcessRunning + 'static) -> Self {
        Self {
            builds_root: builds_root.into(),
            runner: Arc::new(runner),
            timeout: Duration::from_hours(1),
        }
    }

    /// `~/Library/Application Support/Crampet/builds`.
    pub fn default_builds_root() -> PathBuf {
        application_support().join("Crampet/builds")
    }

    /// What every build passes: no signing (the simulator doesn't need it, CI has no identity),
    /// only this Mac's architecture (a generic destination builds both otherwise, at nearly twice
    /// the time), and no prompt to trust a package's macros and plugins, which a CLI build can't
    /// answer.
    pub(crate) fn build_arguments() -> Vec<String> {
        vec![
            "-skipMacroValidation".to_owned(),
            "-skipPackagePluginValidation".to_owned(),
            format!("ARCHS={}", Self::host_architecture()),
            "CODE_SIGNING_ALLOWED=NO".to_owned(),
        ]
    }

    pub(crate) fn host_architecture() -> &'static str {
        Architecture::host().as_str()
    }
}

#[async_trait]
impl BuildStrategy for XcodeBuildStrategy {
    /// Builds `target` in the checkout's `DerivedData` and returns a copy of its `.app` that the
    /// next build can't change (D48). The other checkouts are pruned while Xcode builds.
    async fn build(
        &self,
        target: &AppTarget,
        project: &ProjectId,
        root: &Path,
        force: bool,
    ) -> Result<Build, CrampetError> {
        let AppTarget::Ios(ios) = target;
        let folder = self.builds_root.join(project.as_str());
        let checkout = Checkout::new(root, &folder);
        let app = with_exclusive_lock(&checkout.lock(), || async {
            checkout.record_build();
            if force {
                checkout.discard_derived_data();
            }
            // Both run while Xcode builds, as tasks of their own (Swift's `async let`); dropping
            // the build leaves them to finish, which is safe as each holds the lock it needs.
            // What's discarded (now, or by a build that crashed) has a name of its own.
            let deleted = tokio::task::spawn_blocking({
                let checkout = checkout.clone();
                move || {
                    checkout.delete_discarded();
                    checkout.delete_old_apps(Self::APPS_KEPT_FOR);
                }
            });
            // Whether this build works doesn't matter to the others' pruning.
            let pruned = tokio::spawn({
                let checkout = checkout.clone();
                async move { checkout.prune_others(Self::PRUNE_AFTER).await }
            });

            let mut arguments = vec!["build".to_owned(), "-quiet".to_owned()];
            arguments.extend(container_arguments(&ios.container, root));
            arguments.extend([
                "-scheme".to_owned(),
                ios.scheme.clone(),
                "-configuration".to_owned(),
                ios.configuration.clone(),
                "-destination".to_owned(),
                "generic/platform=iOS Simulator".to_owned(),
                "-derivedDataPath".to_owned(),
                folder_argument(&checkout.derived_data()),
            ]);
            arguments.extend(Self::build_arguments());
            arguments.push(format!(
                "CONFIGURATION_BUILD_DIR={}",
                folder_argument(&checkout.products(&ios.configuration))
            ));
            let output =
                xcodebuild(self.runner.as_ref(), arguments, Some(self.timeout), false).await;
            let _ = tokio::join!(deleted, pruned);
            let output = output?;
            if !output.succeeded() {
                return Err(build_failure(
                    &output,
                    &format!("scheme `{}`", ios.scheme),
                    &checkout.failed_log(),
                ));
            }
            let _ = std::fs::remove_file(checkout.failed_log());
            let (checkout, ios) = (checkout.clone(), ios.clone());
            blocking(move || checkout.app(&ios).and_then(|app| checkout.clone_app(&app))).await
        })
        .await?;
        let artifact = app.clone();
        let fingerprint = blocking(move || fingerprint(&artifact)).await?;
        Ok(Build {
            target: target.clone(),
            fingerprint,
            artifact: app,
            created_at: SystemTime::now(),
        })
    }
}

/// A folder as Foundation spells a directory URL's path, with a trailing `/`, so the command is
/// the one the Swift build ran.
fn folder_argument(folder: &Path) -> String {
    format!("{}/", folder.display())
}

/// `~/Library/Application Support`.
pub(crate) fn application_support() -> PathBuf {
    std::env::home_dir()
        .unwrap_or_default()
        .join("Library/Application Support")
}

/// SHA-256 over the relative path and bytes of every file in the `app` bundle, as 16 hex digits.
/// The whole bundle, as a Debug build's code is in `<App>.debug.dylib`, not the executable, and a
/// resource can change what a run sees too. `BUILD_FAILED` when the bundle can't be read.
pub(crate) fn fingerprint(app: &Path) -> Result<String, CrampetError> {
    let mut files = Vec::new();
    regular_files(app, "", &mut files).map_err(|error| {
        CrampetError::new(
            Code::BuildFailed,
            format!("Can't read `{}`: {error}", app.display()),
        )
    })?;
    Ok(short_hex(&content_hash(app, &files)?))
}

/// The regular files below `folder`, as paths relative to the bundle; like Foundation's
/// enumerator, symlinks aren't followed.
fn regular_files(folder: &Path, prefix: &str, files: &mut Vec<String>) -> std::io::Result<()> {
    for entry in std::fs::read_dir(folder)? {
        let entry = entry?;
        let name = entry.file_name().to_string_lossy().into_owned();
        let relative = if prefix.is_empty() {
            name
        } else {
            format!("{prefix}/{name}")
        };
        let kind = entry.file_type()?;
        if kind.is_dir() {
            regular_files(&entry.path(), &relative, files)?;
        } else if kind.is_file() {
            files.push(relative);
        }
    }
    Ok(())
}

#[cfg(test)]
fn canonical_path_for_tests(path: &Path) -> String {
    checkout::canonical_path(path)
}

#[cfg(test)]
mod tests;
