use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};

use crampet_primitives::CrampetError;
use crampet_primitives::error::Code;
use crampet_processes::{ProcessRunner, ProcessRunning};

use crate::build::{application_support, uuid_text};
use crate::elapsed_ms;
use crate::files::{content_hash, hex, remove_item, xctestrun_file};
use crate::toolchain::{Xcode, build_failure, xcodebuild};

/// Builds `CrampetDriver` (`build-for-testing`) into a cache and returns its `.xctestrun`.
///
/// The cache key is Crampet's version, the Xcode build version and a hash of the driver's sources
/// (D55): the app and the CLI of one version share a build, two versions never do, and a new
/// Xcode or any change to the driver, a module it compiles or its package pins triggers one
/// rebuild. Layout:
///
/// ```text
/// <cache_root>/<version>/<xcode-build>/<source-hash>/Products/*.xctestrun, Debug-iphonesimulator/…
/// <cache_root>/<version>/<xcode-build>/<source-hash>.failed.log   the key's last failed build
/// <cache_root>/<version>/SourcePackages/   package clones, shared by the version's keys only, so
///                                          two versions building at once never share a checkout
/// ```
///
/// Only `Build/Products` is kept (an `.xctestrun` references its products relative to itself),
/// moved into place atomically so a crashed or concurrent build never leaves a half-written
/// entry. The layout is the one the Swift build used, so the cache it filled is still read.
#[derive(Debug, Clone)]
pub struct DriverBuild {
    /// Repo-shaped root holding `SOURCE_FOLDERS`, `PROJECT` and `MANIFEST`.
    pub source_root: PathBuf,
    pub cache_root: PathBuf,
    pub crampet_version: String,
    runner: Arc<dyn ProcessRunning>,
    pub timeout: Duration,
}

/// A built driver.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct DriverBuildProduct {
    pub xctestrun: PathBuf,
    pub cache_key: String,
    /// `true` when the cache already had this build.
    pub was_cached: bool,
}

impl DriverBuild {
    /// What the build reads below `source_root`: the folders its key hashes (the driver project
    /// with its `Package.resolved`, its targets and the package they compile), and that package's
    /// manifest. `DriverSources::locate` checks for the same. The package's tests and `.build`
    /// folder aren't among them.
    pub const SOURCE_FOLDERS: [&str; 4] = [
        Self::PROJECT,
        "drivers/ios/CrampetDriverHost",
        "drivers/ios/CrampetDriverUITests",
        "drivers/ios/CrampetDriverCore/Sources",
    ];
    pub const PROJECT: &str = "drivers/ios/CrampetDriver.xcodeproj";
    pub const MANIFEST: &str = "drivers/ios/CrampetDriverCore/Package.swift";

    pub fn new(source_root: impl Into<PathBuf>) -> Self {
        Self::with_runner(source_root, ProcessRunner::default())
    }

    pub fn with_runner(
        source_root: impl Into<PathBuf>,
        runner: impl ProcessRunning + 'static,
    ) -> Self {
        Self {
            source_root: source_root.into(),
            cache_root: Self::default_cache_root(),
            crampet_version: crampet_primitives::VERSION.to_owned(),
            runner: Arc::new(runner),
            timeout: Duration::from_mins(20),
        }
    }

    #[must_use]
    pub fn with_cache_root(mut self, cache_root: impl Into<PathBuf>) -> Self {
        self.cache_root = cache_root.into();
        self
    }

    #[must_use]
    pub fn with_crampet_version(mut self, version: impl Into<String>) -> Self {
        self.crampet_version = version.into();
        self
    }

    /// `~/Library/Application Support/Crampet/driver`.
    pub fn default_cache_root() -> PathBuf {
        application_support().join("Crampet/driver")
    }

    /// Returns the cached `.xctestrun` for this Xcode and these sources, building it first if
    /// needed. `BUILD_FAILED` (with the log path as hint) when `xcodebuild` fails.
    pub async fn build(&self, xcode: Option<&Xcode>) -> Result<DriverBuildProduct, CrampetError> {
        let started = Instant::now();
        let xcode = match xcode {
            Some(xcode) => xcode.clone(),
            None => Xcode::current(self.runner.as_ref()).await?,
        };
        let key = self.cache_key(&xcode)?;
        let entry = self.cache_root.join(&key);
        if let Some(xctestrun) = xctestrun_in(&entry) {
            tracing::info!(
                cache_hit = true,
                cache_key = %key,
                elapsed_ms = elapsed_ms(started),
                "driver build ready"
            );
            return Ok(DriverBuildProduct {
                xctestrun,
                cache_key: key,
                was_cached: true,
            });
        }

        let parent = entry.parent().unwrap_or(&self.cache_root).to_path_buf();
        std::fs::create_dir_all(&parent).map_err(|error| internal(&parent, error))?;
        let entry_name = entry
            .file_name()
            .map_or_else(String::new, |n| n.to_string_lossy().into_owned());
        let staging = Staging(parent.join(format!(".{entry_name}.{}", uuid_text())));
        let derived_data = staging.0.join("DerivedData");

        tracing::debug!(
            cache_key = %key,
            derived_data = %derived_data.display(),
            source_packages = %self.source_packages().display(),
            "driver cache miss, building"
        );
        let output = xcodebuild(
            self.runner.as_ref(),
            [
                "build-for-testing",
                "-project",
                &self.source_root.join(Self::PROJECT).to_string_lossy(),
                "-scheme",
                "CrampetDriver",
                "-destination",
                "generic/platform=iOS Simulator",
                "-derivedDataPath",
                &derived_data.to_string_lossy(),
                "-clonedSourcePackagesDirPath",
                &self.source_packages().to_string_lossy(),
                // The pins the key hashed, not whatever the shared clones last resolved: without
                // it a build could resolve newer packages, rewrite Package.resolved and cache them
                // under the old key (#157).
                "-onlyUsePackageVersionsFromResolvedFile",
                "-quiet",
            ]
            .iter()
            .map(|&argument| argument.to_owned())
            .collect(),
            Some(self.timeout),
            false,
        )
        .await?;
        if !output.succeeded() {
            return Err(build_failure(
                &output,
                "CrampetDriver",
                &self.cache_root.join(format!("{key}.failed.log")),
            ));
        }

        let products = staging.0.join("Products");
        std::fs::rename(derived_data.join("Build/Products"), &products)
            .map_err(|error| internal(&products, error))?;
        remove_item(&derived_data).map_err(|error| internal(&derived_data, error))?;
        if xctestrun_in(&staging.0).is_none() {
            return Err(CrampetError::new(
                Code::BuildFailed,
                "CrampetDriver built, but no .xctestrun was produced",
            ));
        }
        if let Err(error) = rename_new(&staging.0, &entry) {
            // Another build of the same key won the race; use it.
            if xctestrun_in(&entry).is_none() {
                return Err(internal(&entry, error));
            }
        }
        let Some(xctestrun) = xctestrun_in(&entry) else {
            return Err(CrampetError::new(
                Code::Internal,
                format!("Driver cache entry {} is incomplete", entry.display()),
            ));
        };
        tracing::info!(
            cache_hit = false,
            cache_key = %key,
            elapsed_ms = elapsed_ms(started),
            "driver built"
        );
        Ok(DriverBuildProduct {
            xctestrun,
            cache_key: key,
            was_cached: false,
        })
    }

    /// Where this version's builds clone the packages the driver depends on.
    pub(crate) fn source_packages(&self) -> PathBuf {
        self.cache_root
            .join(&self.crampet_version)
            .join("SourcePackages")
    }

    /// `<crampet-version>/<xcode-build>/<first 16 hex chars of the source hash>`, the entry's
    /// path below `cache_root`.
    pub fn cache_key(&self, xcode: &Xcode) -> Result<String, CrampetError> {
        Ok(format!(
            "{}/{}/{}",
            self.crampet_version,
            xcode.build_version,
            &self.source_hash()?[..16]
        ))
    }

    /// SHA-256 over the relative path and contents of every file the driver build reads from
    /// this repo: `SOURCE_FOLDERS` and `MANIFEST`. Ignores `xcuserdata`, `.DS_Store` and
    /// Markdown.
    pub fn source_hash(&self) -> Result<String, CrampetError> {
        let mut paths = vec![Self::MANIFEST.to_owned()];
        for directory in Self::SOURCE_FOLDERS {
            let folder = self.source_root.join(directory);
            if !folder.is_dir() {
                return Err(CrampetError::new(
                    Code::BuildFailed,
                    format!("CrampetDriver sources not found at {}", folder.display()),
                ));
            }
            source_files(&folder, directory, &mut paths);
        }
        Ok(hex(&content_hash(&self.source_root, &paths)?))
    }
}

/// The files below `folder` the key hashes, as `<prefix>/<relative path>`. Like Foundation's
/// enumerator, symlinks aren't followed and unreadable folders are skipped.
fn source_files(folder: &Path, prefix: &str, paths: &mut Vec<String>) {
    let Ok(entries) = std::fs::read_dir(folder) else {
        return;
    };
    for entry in entries.filter_map(Result::ok) {
        let name = entry.file_name().to_string_lossy().into_owned();
        if name == "xcuserdata" {
            continue;
        }
        let relative = format!("{prefix}/{name}");
        let Ok(kind) = entry.file_type() else {
            continue;
        };
        if kind.is_dir() {
            source_files(&entry.path(), &relative, paths);
        } else if kind.is_file()
            && name != ".DS_Store"
            && Path::new(&name).extension().is_none_or(|e| e != "md")
        {
            paths.push(relative);
        }
    }
}

fn xctestrun_in(entry: &Path) -> Option<PathBuf> {
    xctestrun_file(&entry.join("Products"))
}

/// Moves `from` to `to`, failing rather than replacing when `to` exists, as Foundation's
/// `moveItem` does.
fn rename_new(from: &Path, to: &Path) -> std::io::Result<()> {
    if to.exists() {
        return Err(std::io::Error::from(std::io::ErrorKind::AlreadyExists));
    }
    std::fs::rename(from, to)
}

#[track_caller]
fn internal(path: &Path, error: std::io::Error) -> CrampetError {
    CrampetError::new(Code::Internal, format!("{}: {error}", path.display())).with_source(error)
}

/// The staging folder, removed however the build ends.
struct Staging(PathBuf);

impl Drop for Staging {
    fn drop(&mut self) {
        let _ = remove_item(&self.0);
    }
}
