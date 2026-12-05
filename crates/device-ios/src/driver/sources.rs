use std::collections::HashMap;
use std::path::{Component, Path, PathBuf};

use crampet_primitives::error::Code;
use crampet_primitives::{CrampetError, Listed};

use super::{DriverBuild, DriverProducts};

/// The folder `CrampetDriver` is in and why it was picked (D55; the layout is in
/// docs/device-layer/ios.md, "Where the driver is"): sources laid out like the repo, which
/// `DriverBuild` builds, or in an install the built `products`, used as they are (#138).
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct DriverSources {
    pub root: PathBuf,
    pub origin: SourcesOrigin,
    /// What an install ships in `root`; `None` for sources.
    pub products: Option<DriverProducts>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum SourcesOrigin {
    /// `CRAMPET_DRIVER_SOURCES`.
    Environment,
    /// `../share/crampet/driver` next to the executable: a Homebrew-style prefix (#138).
    Share,
    /// `../Resources/driver` next to the executable: the app bundle's copy (#138).
    AppResources,
    /// The checkout `crampet` was compiled in (`cargo run`).
    Checkout,
}

impl DriverSources {
    /// The environment variable that overrides where the driver's sources are.
    pub const VARIABLE: &str = "CRAMPET_DRIVER_SOURCES";

    pub fn new(root: impl Into<PathBuf>, origin: SourcesOrigin) -> Self {
        Self {
            root: root.into(),
            origin,
            products: None,
        }
    }

    /// Where this process's driver is: `locate` with the running executable, the process
    /// environment and the compiled checkout.
    pub fn locate_current(environment: &HashMap<String, String>) -> Result<Self, CrampetError> {
        Self::locate(
            std::env::current_exe().ok().as_deref(),
            environment,
            &Self::compiled_checkout(),
        )
    }

    /// The first of `SourcesOrigin`'s candidates, in order, that has the driver (D55); a `None`
    /// `executable` skips the two next to it. Those two take built products first, then sources
    /// (the fallback until #145, D55); the others take only sources.
    ///
    /// `CONFIG_INVALID` when `CRAMPET_DRIVER_SOURCES` names a folder without them (it never falls
    /// through to another), `BUILD_FAILED` when no candidate has the driver.
    pub fn locate(
        executable: Option<&Path>,
        environment: &HashMap<String, String>,
        checkout: &Path,
    ) -> Result<Self, CrampetError> {
        if let Some(path) = environment.get(Self::VARIABLE).filter(|p| !p.is_empty()) {
            // `~` too: a quoted or env-file value reaches us unexpanded.
            let root = standardized(&absolute(&expand_tilde(path)));
            if !has_driver_sources(&root) {
                let needed: Vec<&str> = [DriverBuild::MANIFEST, DriverBuild::PROJECT]
                    .into_iter()
                    .chain(DriverBuild::SOURCE_FOLDERS.into_iter().skip(1))
                    .collect();
                return Err(CrampetError::new(
                    Code::ConfigInvalid,
                    format!(
                        "{} is {}, which doesn't hold CrampetDriver's sources",
                        Self::VARIABLE,
                        root.display()
                    ),
                )
                .with_hint(format!(
                    "Point it at a Crampet checkout, or any folder with {}, or unset it",
                    needed.listed()
                )));
            }
            return Ok(Self::new(root, SourcesOrigin::Environment));
        }

        let mut candidates = Vec::new();
        if let Some(executable) = executable {
            let resolved = std::fs::canonicalize(executable).unwrap_or(executable.to_path_buf());
            let bin = resolved.parent().unwrap_or(Path::new("/"));
            for (path, origin) in [
                ("share/crampet/driver", SourcesOrigin::Share),
                ("Resources/driver", SourcesOrigin::AppResources),
            ] {
                let root = standardized(&bin.join("..").join(path));
                let products = DriverProducts::find(&root);
                candidates.push(Self {
                    root,
                    origin,
                    products,
                });
            }
        }
        candidates.push(Self::new(checkout, SourcesOrigin::Checkout));
        if let Some(found) = candidates
            .iter()
            .find(|c| c.products.is_some() || has_driver_sources(&c.root))
        {
            return Ok(found.clone());
        }

        let looked: Vec<String> = candidates
            .iter()
            .map(|c| format!("  {}", c.root.display()))
            .collect();
        Err(CrampetError::new(
            Code::BuildFailed,
            format!("CrampetDriver isn't in any of:\n{}", looked.join("\n")),
        )
        .with_hint(format!(
            "Set {} to a Crampet checkout, or reinstall crampet: its package ships the built \
             driver in share/crampet/driver (Homebrew) or Contents/Resources/driver (the app)",
            Self::VARIABLE
        )))
    }

    /// The Crampet checkout this crate was compiled in, whether or not it's still there.
    pub fn compiled_checkout() -> PathBuf {
        // crates/device-ios → the checkout.
        standardized(&Path::new(env!("CARGO_MANIFEST_DIR")).join("../.."))
    }
}

fn has_driver_sources(root: &Path) -> bool {
    root.join(DriverBuild::MANIFEST).exists()
        && root.join(DriverBuild::PROJECT).exists()
        && DriverBuild::SOURCE_FOLDERS
            .iter()
            .all(|folder| root.join(folder).is_dir())
}

fn expand_tilde(path: &str) -> PathBuf {
    match path.strip_prefix('~') {
        Some(rest) if rest.is_empty() || rest.starts_with('/') => std::env::home_dir()
            .unwrap_or_default()
            .join(rest.trim_start_matches('/')),
        _ => PathBuf::from(path),
    }
}

fn absolute(path: &Path) -> PathBuf {
    std::path::absolute(path).unwrap_or_else(|_| path.to_path_buf())
}

/// `.` and `..` removed by name, as Foundation's `standardized` does.
fn standardized(path: &Path) -> PathBuf {
    let mut normal = PathBuf::new();
    for component in path.components() {
        match component {
            Component::CurDir => {}
            Component::ParentDir => {
                normal.pop();
            }
            other => normal.push(other),
        }
    }
    normal
}
