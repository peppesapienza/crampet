//! A project's checkout on disk.

use std::collections::BTreeMap;
use std::fs::{self, OpenOptions};
use std::io::{ErrorKind, Write};
use std::path::{Path, PathBuf};
use std::time::SystemTime;

use crampet_primitives::CrampetError;
use crampet_primitives::error::Code;
use crampet_projects::{Project, ProjectConfig};

use crate::flow_files::FlowFiles;
use crate::write_atomically;

/// A project's checkout on disk: the root folder and the `.crampet` folder in it, which holds
/// `crampet.yaml` and `flows/` (docs/02-architecture.md §5). An environment's files under `env/`
/// are the Secrets adapter's.
///
/// The root has its symbolic links resolved, so the same checkout reached through different
/// paths (`/tmp` and `/private/tmp`) is one root.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct ProjectFolder {
    pub root: PathBuf,
}

impl ProjectFolder {
    /// A project's files at `root`, which needn't exist yet.
    pub fn new(root: &Path) -> Self {
        Self {
            root: resolving_links(root),
        }
    }

    /// The project `folder` is in: the nearest folder, itself or a parent, holding a `.crampet`
    /// folder (or a link to one), as git finds a repository. `INVALID_ARGS` when there's none.
    pub fn containing(folder: &Path) -> Result<Self, CrampetError> {
        let start = Self::new(folder).root;
        let found = start
            .ancestors()
            .find(|candidate| candidate.join(".crampet").is_dir())
            .ok_or_else(|| {
                CrampetError::new(
                    Code::InvalidArguments,
                    format!("No Crampet project at {} or above it", folder.display()),
                )
                .with_hint("Pass a folder in the project, or run `crampet init` in its root")
            })?;
        Ok(Self::new(found))
    }

    pub fn directory(&self) -> PathBuf {
        self.root.join(".crampet")
    }

    pub fn config_file(&self) -> PathBuf {
        self.directory().join("crampet.yaml")
    }

    /// The project's flow files, in `.crampet/flows`, which may not exist yet.
    pub fn flows(&self) -> FlowFiles {
        FlowFiles::new(self.directory().join("flows"))
    }

    /// The project here, its config read from disk (fails as `config`).
    pub fn project(&self) -> Result<Project, CrampetError> {
        Ok(Project::new(self.root.clone(), self.config()?))
    }

    /// Reads `.crampet/crampet.yaml`. `INVALID_ARGS` when there's none, `CONFIG_INVALID` when it
    /// doesn't read.
    pub fn config(&self) -> Result<ProjectConfig, CrampetError> {
        let file = self.config_file();
        if !file.exists() {
            return Err(CrampetError::new(
                Code::InvalidArguments,
                format!("No crampet.yaml in {}", self.directory().display()),
            )
            .with_hint("Run `crampet init` in the project's root"));
        }
        let text = fs::read_to_string(&file).map_err(|error| {
            CrampetError::new(
                Code::Internal,
                format!("Couldn't read {}: {error}", file.display()),
            )
        })?;
        ProjectConfig::from_yaml_text(&text, Some(".crampet/crampet.yaml"))
    }

    /// When each flow file and `crampet.yaml` was last written, and its size: it differs once one
    /// is edited, added, renamed or removed. `None` when the flows can't be listed, as while a
    /// folder of them is being removed.
    #[must_use]
    pub fn stamps(&self) -> Option<BTreeMap<PathBuf, (SystemTime, u64)>> {
        let flows = self.flows().files().ok()?;
        let stamps = flows
            .into_iter()
            .chain([self.config_file()])
            .filter_map(|file| {
                let metadata = fs::metadata(&file).ok()?;
                let stamp = (metadata.modified().ok()?, metadata.len());
                Some((file, stamp))
            })
            .collect();
        Some(stamps)
    }

    /// Checks that the project is still here before a use case reads or writes its files: a
    /// moved or deleted folder would otherwise read as a project with no flows, or get an
    /// environment's file written where the project was. `INVALID_ARGS` when `.crampet` isn't a
    /// folder anymore.
    pub fn check_exists(&self) -> Result<(), CrampetError> {
        if self.directory().is_dir() {
            return Ok(());
        }
        Err(CrampetError::new(
            Code::InvalidArguments,
            format!("No Crampet project at {} anymore", self.root.display()),
        )
        .with_hint("If the project moved, open it again in its new folder"))
    }

    /// Makes this folder a project: creates `.crampet/flows/`, then writes `.crampet/crampet.yaml`
    /// in canonical form, last, so a project is there only once its config is.
    /// `INVALID_ARGS` when `root` isn't a folder or already holds a `crampet.yaml` (one written
    /// meanwhile included); `INTERNAL` naming the file that couldn't be written.
    pub fn create(&self, config: &ProjectConfig) -> Result<(), CrampetError> {
        self.check_can_create()?;
        let flows = self.flows().directory;
        fs::create_dir_all(&flows).map_err(|error| write_failed(&flows, error))?;
        let file = self.config_file();
        let written = OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&file)
            .and_then(|mut handle| handle.write_all(config.yaml().as_bytes()));
        match written {
            Ok(()) => Ok(()),
            Err(error) if error.kind() == ErrorKind::AlreadyExists => Err(self.already_a_project()),
            Err(error) => Err(write_failed(&file, error)),
        }
    }

    /// Replaces the project's `crampet.yaml` with `config` in canonical form; comments aren't
    /// kept (O4). `INTERNAL` naming the file when it can't be written.
    pub fn save(&self, config: &ProjectConfig) -> Result<(), CrampetError> {
        let file = self.config_file();
        write_atomically(&file, config.yaml().as_bytes())
            .map_err(|error| write_failed(&file, error))
    }

    /// Whether `create` could make this folder a project, checked before slower work.
    /// `INVALID_ARGS` when `root` isn't a folder or already holds a `crampet.yaml`.
    pub fn check_can_create(&self) -> Result<(), CrampetError> {
        if !self.root.is_dir() {
            return Err(CrampetError::new(
                Code::InvalidArguments,
                format!("`{}` isn't a folder", self.root.display()),
            ));
        }
        if self.config_file().exists() {
            return Err(self.already_a_project());
        }
        Ok(())
    }

    #[track_caller]
    fn already_a_project(&self) -> CrampetError {
        CrampetError::new(
            Code::InvalidArguments,
            format!("{} is already a Crampet project", self.root.display()),
        )
        .with_hint("Its config is .crampet/crampet.yaml: edit it, or open the project")
    }
}

#[track_caller]
fn write_failed(path: &Path, error: std::io::Error) -> CrampetError {
    CrampetError::new(
        Code::Internal,
        format!("Couldn't write {}: {error}", path.display()),
    )
    .with_source(error)
}

/// `path` made absolute, with `.` and `..` removed and the links in the part that exists
/// resolved, as Foundation's `standardizedFileURL.resolvingSymlinksInPath()`.
fn resolving_links(path: &Path) -> PathBuf {
    let absolute = std::path::absolute(path).unwrap_or_else(|_| path.to_path_buf());
    let mut existing = absolute.as_path();
    let mut rest = Vec::new();
    let resolved = loop {
        if let Ok(resolved) = fs::canonicalize(existing) {
            break resolved;
        }
        match (existing.parent(), existing.file_name()) {
            (Some(parent), Some(name)) => {
                rest.push(name.to_owned());
                existing = parent;
            }
            _ => break existing.to_path_buf(),
        }
    };
    let joined = rest
        .into_iter()
        .rev()
        .fold(resolved, |path, name| path.join(name));
    platform_form(joined)
}

/// Foundation drops `/private` from a resolved path when what's left exists (`/private/tmp` is
/// `/tmp`), and the Swift build stored roots that way: the Rust build must name them alike.
#[cfg(target_os = "macos")]
fn platform_form(path: PathBuf) -> PathBuf {
    match path.strip_prefix("/private") {
        Ok(rest) if Path::new("/").join(rest).exists() => Path::new("/").join(rest),
        _ => path,
    }
}

/// `canonicalize` gives a verbatim path (`\\?\C:\…`); a plain drive path is what users and other
/// tools see.
#[cfg(windows)]
fn platform_form(path: PathBuf) -> PathBuf {
    let text = path.to_string_lossy();
    match text.strip_prefix(r"\\?\") {
        Some(rest) if rest.as_bytes().get(1) == Some(&b':') => PathBuf::from(rest),
        _ => path,
    }
}

#[cfg(not(any(target_os = "macos", windows)))]
fn platform_form(path: PathBuf) -> PathBuf {
    path
}
