//! Works out what a project folder holds. Cross-platform stacks win over the Xcode projects they
//! generate (a React Native app's `ios/App.xcworkspace` is `reactNative`, not `iosNative`).
//! Unsupported kinds are reported in the descriptor, not returned as errors.

use std::collections::{BTreeMap, BTreeSet};
use std::fmt;
use std::fs;
use std::path::Path;
use std::sync::Arc;
use std::time::Duration;

use crampet_primitives::CrampetError;
use crampet_primitives::error::Code;
use serde::Deserialize;

use crate::config::{Container, IosTarget};
use crate::{AppTarget, ProjectDescriptor, ProjectKind, XcodeProjectReader};

/// The kind of app in a folder, from the files at its root and the Xcode projects and workspaces
/// near it, and for a native iOS app the schemes that build it, from `XcodeProjectReader`.
#[derive(Clone)]
pub struct ProjectInspector {
    xcode: Arc<dyn XcodeProjectReader>,
    time_limit: Duration,
}

impl fmt::Debug for ProjectInspector {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("ProjectInspector")
            .field("time_limit", &self.time_limit)
            .finish_non_exhaustive()
    }
}

impl ProjectInspector {
    /// Every scheme costs an `xcodebuild` call of a few seconds, and the first may resolve Swift
    /// packages; ten minutes covers a large workspace.
    pub const DEFAULT_TIME_LIMIT: Duration = Duration::from_secs(600);

    pub fn new(xcode: impl XcodeProjectReader + 'static) -> Self {
        Self {
            xcode: Arc::new(xcode),
            time_limit: Self::DEFAULT_TIME_LIMIT,
        }
    }

    #[must_use]
    pub fn with_time_limit(mut self, time_limit: Duration) -> Self {
        self.time_limit = time_limit;
        self
    }

    /// Fails with `INVALID_ARGS` when `root` isn't a folder, `TIMEOUT` when asking about the
    /// schemes takes longer than the time limit, and with what `XcodeProjectReader` fails with.
    /// Needs a Tokio runtime with its timer.
    pub async fn inspect(&self, root: &Path) -> Result<ProjectDescriptor, CrampetError> {
        let files = ProjectFiles::new(root)?;
        let found = files.descriptor();
        if found.kind != ProjectKind::IosNative {
            return Ok(found);
        }
        // Timing out drops the read, which tears down a running `xcodebuild`.
        let read = self.read_targets(files.containers(), root, found);
        match tokio::time::timeout(self.time_limit, read).await {
            Ok(descriptor) => descriptor,
            // Swift prints the limit as a `Duration`: `600.0 seconds`.
            Err(_) => Err(CrampetError::new(
                Code::Timeout,
                format!(
                    "Reading the schemes of `{}` took longer than {:?} seconds",
                    root.display(),
                    self.time_limit.as_secs_f64()
                ),
            )
            .with_hint(
                "Check that `xcodebuild -list` answers quickly for the app's project or workspace.",
            )),
        }
    }

    /// Asks about every scheme of every container. An app another container's scheme of the same
    /// name already builds (two workspaces holding the same project) is one target.
    async fn read_targets(
        &self,
        containers: Vec<Container>,
        root: &Path,
        found: ProjectDescriptor,
    ) -> Result<ProjectDescriptor, CrampetError> {
        let mut evidence = found.evidence;
        let mut targets: Vec<IosTarget> = Vec::new();
        for container in containers {
            let schemes = self.xcode.schemes(&container, root).await?;
            if schemes.is_empty() {
                evidence.push(format!("`{}` has no schemes", container.path()));
            }
            for scheme in schemes {
                let apps = self.xcode.apps(&scheme, &container, root).await?;
                if apps.is_empty() {
                    evidence.push(format!("scheme `{scheme}` builds no iOS app"));
                }
                for app in apps {
                    let target =
                        IosTarget::new(container.clone(), scheme.clone(), app.bundle_id.clone())
                            .with_configuration(app.configuration.clone());
                    if let Some(same) = targets.iter().find(|other| other.builds_as(&target)) {
                        evidence.push(format!(
                            "scheme `{scheme}` in `{}` builds the same app as in `{}`",
                            container.path(),
                            same.container.path()
                        ));
                        continue;
                    }
                    evidence.push(format!(
                        "scheme `{scheme}` builds `{}` ({}, {})",
                        app.target, app.bundle_id, app.configuration
                    ));
                    targets.push(target);
                }
            }
        }
        Ok(ProjectDescriptor::new(
            found.kind,
            evidence,
            targets.into_iter().map(AppTarget::Ios).collect(),
        ))
    }
}

impl IosTarget {
    /// Whether `other` builds the same app the same way, from whichever container.
    fn builds_as(&self, other: &IosTarget) -> bool {
        self.scheme == other.scheme
            && self.configuration == other.configuration
            && self.bundle_id == other.bundle_id
    }
}

/// Folders that hold dependencies or build products, never the app's own project.
const SKIPPED: [&str; 6] = [
    "node_modules",
    "Pods",
    "Carthage",
    "DerivedData",
    "build",
    "vendor",
];
const DEPTH: usize = 2;
const GRADLE_FILES: [&str; 4] = [
    "settings.gradle.kts",
    "settings.gradle",
    "build.gradle.kts",
    "build.gradle",
];

/// What a project folder holds, as far as telling its kind goes: the markers at its root, and the
/// Xcode projects and workspaces in it and up to two folders down (`ios/`, `apps/ios/`). Paths
/// are relative to the root and use `/` on every OS, as `crampet.yaml` writes them.
#[derive(Default)]
struct ProjectFiles {
    /// Nearest first, then by name.
    projects: Vec<String>,
    /// Standalone workspaces (not the one inside every `.xcodeproj`), like `projects`.
    workspaces: Vec<String>,
    /// The names of `package.json`'s dependencies and dev dependencies; `None` without one.
    package_dependencies: Option<BTreeSet<String>>,
    /// What reading the markers ran into (an invalid `package.json`), for the evidence.
    notes: Vec<String>,
    /// `pubspec.yaml`'s text; `None` without one.
    pubspec: Option<String>,
    /// The first Gradle build file at the root.
    gradle_file: Option<&'static str>,
    has_swift_package: bool,
}

impl ProjectFiles {
    fn new(root: &Path) -> Result<Self, CrampetError> {
        if !root.is_dir() {
            return Err(CrampetError::new(
                Code::InvalidArguments,
                format!("`{}` isn't a folder", root.display()),
            ));
        }
        let mut files = ProjectFiles::default();
        files.read_markers(root);
        files.scan(root, "", 0);
        let order = |path: &String| (path.split('/').count(), path.clone());
        files.projects.sort_by_key(order);
        files.workspaces.sort_by_key(order);
        Ok(files)
    }

    /// The containers that hold the app's schemes: every workspace, and every project without a
    /// workspace in its folder (`CocoaPods` and multi-project apps build through the workspace next
    /// to the project).
    fn containers(&self) -> Vec<Container> {
        self.workspaces
            .iter()
            .map(|workspace| Container::Workspace(workspace.clone()))
            .chain(
                self.projects
                    .iter()
                    .filter(|project| self.workspace_beside(project).is_none())
                    .map(|project| Container::Project(project.clone())),
            )
            .collect()
    }

    /// The first workspace in the same folder as `project`.
    fn workspace_beside(&self, project: &str) -> Option<&String> {
        self.workspaces
            .iter()
            .find(|workspace| folder(workspace) == folder(project))
    }

    /// The kind and what it was told from; the targets come from `XcodeProjectReader`.
    fn descriptor(&self) -> ProjectDescriptor {
        let mut evidence: Vec<String> = self
            .workspaces
            .iter()
            .chain(&self.projects)
            .map(|path| format!("found `{path}`"))
            .collect();
        if let Some(gradle_file) = self.gradle_file {
            evidence.push(format!("found `{gradle_file}`"));
        }
        if self.has_swift_package {
            evidence.push("found `Package.swift`".to_owned());
        }
        evidence.extend(self.notes.iter().cloned());

        let with = |mut evidence: Vec<String>, more: String| {
            evidence.push(more);
            evidence
        };
        let dependency = |name: &str| {
            self.package_dependencies
                .as_ref()
                .is_some_and(|names| names.contains(name))
                .then(|| format!("`package.json` depends on {name}"))
        };
        if self.pubspec.as_deref().is_some_and(is_flutter) {
            let evidence = with(
                evidence,
                "`pubspec.yaml` depends on the Flutter SDK".to_owned(),
            );
            return ProjectDescriptor::new(ProjectKind::Flutter, evidence, vec![]);
        }
        if let Some(found) = dependency("expo") {
            return ProjectDescriptor::new(ProjectKind::Expo, with(evidence, found), vec![]);
        }
        if let Some(found) = dependency("react-native") {
            return ProjectDescriptor::new(ProjectKind::ReactNative, with(evidence, found), vec![]);
        }
        if let Some(found) = ["@capacitor/core", "@capacitor/ios", "cordova-ios"]
            .into_iter()
            .find_map(dependency)
        {
            let found = format!("{found}, so it's a web app in a native shell");
            return ProjectDescriptor::new(ProjectKind::Web, with(evidence, found), vec![]);
        }
        if !self.workspaces.is_empty() || !self.projects.is_empty() {
            for project in &self.projects {
                if let Some(workspace) = self.workspace_beside(project) {
                    evidence.push(format!("`{project}` is read through `{workspace}`"));
                }
            }
            return ProjectDescriptor::new(ProjectKind::IosNative, evidence, vec![]);
        }
        if self.gradle_file.is_some() {
            return ProjectDescriptor::new(ProjectKind::AndroidNative, evidence, vec![]);
        }
        if self.package_dependencies.is_some() {
            let found = "found `package.json` and no mobile app".to_owned();
            return ProjectDescriptor::new(ProjectKind::Web, with(evidence, found), vec![]);
        }
        if self.has_swift_package {
            evidence.push(
                "a Swift package alone builds no iOS app: it needs an Xcode project".to_owned(),
            );
        }
        ProjectDescriptor::new(ProjectKind::Unknown, evidence, vec![])
    }

    fn read_markers(&mut self, root: &Path) {
        if let Ok(data) = fs::read(root.join("package.json")) {
            if let Ok(package) = serde_json::from_slice::<PackageJson>(&data) {
                self.package_dependencies = Some(package.dependency_names());
            } else {
                self.package_dependencies = Some(BTreeSet::new());
                self.notes
                    .push("`package.json` isn't valid JSON".to_owned());
            }
        }
        if let Ok(data) = fs::read(root.join("pubspec.yaml")) {
            self.pubspec = Some(String::from_utf8_lossy(&data).into_owned());
        }
        self.gradle_file = GRADLE_FILES
            .into_iter()
            .find(|name| root.join(name).exists());
        self.has_swift_package = root.join("Package.swift").exists();
    }

    fn scan(&mut self, folder: &Path, prefix: &str, depth: usize) {
        let mut entries: Vec<(String, std::path::PathBuf)> = fs::read_dir(folder)
            .into_iter()
            .flatten()
            .flatten()
            // A symlink isn't followed, as Foundation's `isDirectory` doesn't follow it.
            .filter(|entry| entry.file_type().is_ok_and(|kind| kind.is_dir()))
            .filter_map(|entry| {
                let name = entry.file_name().into_string().ok()?;
                (!name.starts_with('.')).then(|| (name, entry.path()))
            })
            .collect();
        entries.sort_by(|left, right| left.0.cmp(&right.0));
        let mut subfolders = Vec::new();
        for (name, path) in entries {
            let relative = format!("{prefix}{name}");
            match Path::new(&name)
                .extension()
                .and_then(|extension| extension.to_str())
            {
                Some("xcodeproj") => self.projects.push(relative),
                Some("xcworkspace") => self.workspaces.push(relative),
                // Any other folder, dotted names (`App.iOS`) and bundles alike: the depth limit
                // keeps it cheap.
                _ if !SKIPPED.contains(&name.as_str()) => subfolders.push((path, relative + "/")),
                _ => {}
            }
        }
        if depth >= DEPTH {
            return;
        }
        for (subfolder, prefix) in subfolders {
            self.scan(&subfolder, &prefix, depth + 1);
        }
    }
}

/// The parts of `package.json` that tell a stack.
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct PackageJson {
    dependencies: Option<BTreeMap<String, String>>,
    dev_dependencies: Option<BTreeMap<String, String>>,
}

impl PackageJson {
    fn dependency_names(self) -> BTreeSet<String> {
        self.dependencies
            .into_iter()
            .chain(self.dev_dependencies)
            .flat_map(BTreeMap::into_keys)
            .collect()
    }
}

/// The folder of a relative path, `""` at the root: `ios` for `ios/App.xcodeproj`.
fn folder(path: &str) -> &str {
    path.rfind('/').map_or("", |slash| &path[..slash])
}

/// Whether a `pubspec.yaml` depends on the Flutter SDK (`flutter: { sdk: flutter }`).
fn is_flutter(pubspec: &str) -> bool {
    pubspec
        .split([
            '\n', '\r', '\u{0B}', '\u{0C}', '\u{85}', '\u{2028}', '\u{2029}',
        ])
        .any(|line| line.trim() == "sdk: flutter")
}
