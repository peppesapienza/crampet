//! The ports Projects owns; adapters implement them, `Engine` wires them.

use std::path::{Path, PathBuf};
use std::time::SystemTime;

use async_trait::async_trait;
use crampet_primitives::{CrampetError, ProjectId};

use crate::AppTarget;
use crate::config::Container;

/// An app built from a project's sources, ready to install on a device (docs/03-domain-model.md,
/// Projects).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Build {
    pub target: AppTarget,
    /// A hash of the built app, as 16 hex digits: the same fingerprint is the same app, so a run
    /// records it (`Run.Setup.build`) and two runs tell whether the app under test changed (D47).
    pub fingerprint: String,
    /// What installs on a device: the `.app` for iOS. A copy that belongs to the caller, so a
    /// later build of the same checkout can't change it while it installs; the strategy deletes
    /// it after a day (D48).
    pub artifact: PathBuf,
    /// When the build finished; one with nothing to do finishes quickly.
    pub created_at: SystemTime,
}

/// Builds a project's app for a platform's simulator or emulator (docs/02-architecture.md §5).
/// The platform's own build tool decides what to rebuild (D47): a strategy keeps its build output
/// between builds, so one with nothing to do is quick. `device-ios` implements it on `xcodebuild`.
#[async_trait]
pub trait BuildStrategy: Send + Sync {
    /// Builds the app `target` describes from the project at `root` (the folder that holds
    /// `.crampet/`, which the target's paths are relative to), incrementally unless `force`.
    /// `project` keeps build output per checkout.
    ///
    /// Fails with `BUILD_FAILED` with the build log's path in the hint, `TOOLCHAIN_MISSING`
    /// without the platform's tools, and `UNSUPPORTED` for another platform's target.
    async fn build(
        &self,
        target: &AppTarget,
        project: &ProjectId,
        root: &Path,
        force: bool,
    ) -> Result<Build, CrampetError>;
}

/// A project this machine has opened: its identity (D36) and where it was last seen.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct KnownProject {
    pub id: ProjectId,
    /// The project's root folder when it was last opened; a project that moves keeps its id.
    pub root: PathBuf,
    pub seen_at: SystemTime,
}

/// The projects this machine knows, for the app's sidebar and for run history, which points to
/// them. Implemented by Persistence; only Engine writes to it.
#[async_trait]
pub trait ProjectRepository: Send + Sync {
    /// Records that `project` was opened at `root`, adding it or updating where it is.
    async fn record(
        &self,
        project: &ProjectId,
        root: &Path,
        at: SystemTime,
    ) -> Result<(), CrampetError>;

    /// The known projects, most recently seen first.
    async fn projects(&self) -> Result<Vec<KnownProject>, CrampetError>;
}

/// Where the values of a project's `${secrets.NAME}` come from (D39). The runner asks only when
/// a step types a secret or passes it to the app, and `fill_secret` asks inside `AgentTools`, so a
/// value never enters model context or a log (boundary 7). An implementation that holds values
/// redacts them from `Debug`.
#[async_trait]
pub trait SecretProvider: Send + Sync {
    /// The value of the secret `name` (`[A-Za-z_][A-Za-z0-9_]*`). Never empty. Fails with
    /// `SECRET_NOT_FOUND` when there's none, with a hint saying where to set it.
    async fn secret(&self, name: &str) -> Result<String, CrampetError>;
}

/// What an Xcode project or workspace builds, which its files alone don't tell reliably: its
/// schemes and the iOS apps each one builds. `ProjectInspector` asks it; `device-ios` implements
/// it on `xcodebuild`.
#[async_trait]
pub trait XcodeProjectReader: Send + Sync {
    /// The schemes in `container`, a path relative to `root`: shared ones and the user's own.
    async fn schemes(
        &self,
        container: &Container,
        root: &Path,
    ) -> Result<Vec<String>, CrampetError>;

    /// The iOS apps building `scheme` produces, each in the configuration the scheme runs it
    /// with. Empty when the scheme builds no app (a framework, tests, a macOS app).
    async fn apps(
        &self,
        scheme: &str,
        container: &Container,
        root: &Path,
    ) -> Result<Vec<XcodeApp>, CrampetError>;
}

/// An iOS app target a scheme builds.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct XcodeApp {
    pub target: String,
    pub bundle_id: String,
    /// The build configuration of the scheme's Run action: `Debug` unless the project says
    /// otherwise.
    pub configuration: String,
}
