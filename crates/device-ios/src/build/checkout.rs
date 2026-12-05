use std::path::{Component, Path, PathBuf};
use std::time::{Duration, SystemTime};

use crampet_primitives::CrampetError;
use crampet_primitives::error::Code;
use crampet_projects::config::IosTarget;

use crate::files::{
    SHORT_HEX_LENGTH, copy_item, entry_names, modification_date, property_list_string, remove_item,
    sha256, short_hex,
};

/// Where one checkout of a project builds, named after a hash of its root's path, so two
/// worktrees of a project never share a build database. In the project's folder:
///
/// ```text
/// <checkout>/                    its `DerivedData`
/// <checkout>.lock                held while it builds, or while pruning removes it
/// <checkout>.root                its root's path; written on every build, so dated by the last
/// <checkout>.failed.log          the output of its last build, if that failed
/// <checkout>.apps/<uuid>/        the copies of the app that builds handed out, each its own
///                                folder, swept once they are a day old
/// <checkout>.discarded-<uuid>/   a `DerivedData` `force` moved aside, deleted while the next
///                                build runs
/// ```
#[derive(Debug, Clone)]
pub(crate) struct Checkout {
    pub(crate) folder: PathBuf,
    /// A hash of the root's path, 16 hex digits: what the checkout's files are named after.
    pub(crate) name: String,
    /// The root's resolved path, for `record_build`; `None` for a checkout found by its files.
    root_path: Option<String>,
}

impl Checkout {
    pub(crate) const LOCK_SUFFIX: &str = ".lock";
    pub(crate) const ROOT_SUFFIX: &str = ".root";
    pub(crate) const FAILED_LOG_SUFFIX: &str = ".failed.log";
    pub(crate) const APPS_SUFFIX: &str = ".apps";
    pub(crate) const DISCARDED_INFIX: &str = ".discarded-";

    pub(crate) fn new(root: &Path, folder: &Path) -> Self {
        let path = canonical_path(root);
        Self {
            folder: folder.to_path_buf(),
            name: short_hex(&sha256(path.as_bytes())),
            root_path: Some(path),
        }
    }

    pub(crate) fn named(name: &str, folder: &Path) -> Self {
        Self {
            folder: folder.to_path_buf(),
            name: name.to_owned(),
            root_path: None,
        }
    }

    /// The checkout `file`, an entry of a project's folder, belongs to, if it's one of ours: its
    /// `DerivedData`, lock, root record, log, or a `DerivedData` moved aside.
    pub(crate) fn owning(file: &str, folder: &Path) -> Option<Self> {
        let name = file.get(..SHORT_HEX_LENGTH)?;
        let rest = &file[SHORT_HEX_LENGTH..];
        let is_ours = rest.is_empty()
            || [
                Self::LOCK_SUFFIX,
                Self::ROOT_SUFFIX,
                Self::FAILED_LOG_SUFFIX,
                Self::APPS_SUFFIX,
            ]
            .contains(&rest)
            || rest.starts_with(Self::DISCARDED_INFIX);
        (name.chars().all(|c| c.is_ascii_hexdigit()) && is_ours).then(|| Self::named(name, folder))
    }

    pub(crate) fn derived_data(&self) -> PathBuf {
        self.folder.join(&self.name)
    }

    pub(crate) fn lock(&self) -> PathBuf {
        self.sibling(Self::LOCK_SUFFIX)
    }

    /// The checkout's root and, by when it was last written, when the checkout was last built.
    pub(crate) fn root_record(&self) -> PathBuf {
        self.sibling(Self::ROOT_SUFFIX)
    }

    pub(crate) fn failed_log(&self) -> PathBuf {
        self.sibling(Self::FAILED_LOG_SUFFIX)
    }

    /// The copies of the app that builds of this checkout handed out (D48).
    pub(crate) fn apps(&self) -> PathBuf {
        self.sibling(Self::APPS_SUFFIX)
    }

    pub(crate) fn discarded_prefix(&self) -> String {
        format!("{}{}", self.name, Self::DISCARDED_INFIX)
    }

    fn sibling(&self, suffix: &str) -> PathBuf {
        self.folder.join(format!("{}{suffix}", self.name))
    }

    /// Notes that the checkout is being built now, for pruning to read. Call it holding the lock.
    /// Best effort: without the record, the checkout is pruned only by age.
    pub(crate) fn record_build(&self) {
        if let Some(root) = &self.root_path {
            let _ = std::fs::write(self.root_record(), root);
        }
    }

    /// Moves the `DerivedData` aside, which is instant on one volume, for `delete_discarded` to
    /// delete; the next build starts from clean.
    pub(crate) fn discard_derived_data(&self) {
        let aside = self
            .folder
            .join(format!("{}{}", self.discarded_prefix(), uuid_text()));
        let _ = std::fs::rename(self.derived_data(), aside);
    }

    /// Deletes every `DerivedData` this checkout moved aside, which can take seconds each.
    pub(crate) fn delete_discarded(&self) {
        let prefix = self.discarded_prefix();
        for name in entry_names(&self.folder) {
            if name.starts_with(&prefix) {
                let _ = remove_item(&self.folder.join(name));
            }
        }
    }

    /// What a build gets as `CONFIGURATION_BUILD_DIR` (Xcode's default folder), so a project that
    /// sets its own products folder still builds where `app` looks.
    pub(crate) fn products(&self, configuration: &str) -> PathBuf {
        self.derived_data()
            .join(format!("Build/Products/{configuration}-iphonesimulator"))
    }

    /// The app `target` built: the one in the configuration's products with the target's bundle
    /// id.
    pub(crate) fn app(&self, target: &IosTarget) -> Result<PathBuf, CrampetError> {
        let products = self.products(&target.configuration);
        let mut names: Vec<String> = entry_names(&products)
            .into_iter()
            .filter(|name| Path::new(name).extension().is_some_and(|e| e == "app"))
            .collect();
        names.sort();
        let apps: Vec<(String, Option<String>)> = names
            .into_iter()
            .map(|name| {
                let bundle_id = bundle_id(&products.join(&name));
                (name, bundle_id)
            })
            .collect();
        if let Some((name, _)) = apps
            .iter()
            .find(|(_, id)| id.as_deref() == Some(target.bundle_id.as_str()))
        {
            return Ok(products.join(name));
        }
        let found: Vec<String> = apps
            .iter()
            .map(|(name, id)| format!("`{name}` ({})", id.as_deref().unwrap_or("no bundle id")))
            .collect();
        let built = if found.is_empty() {
            String::new()
        } else {
            format!(": it built {}", found.join(", "))
        };
        Err(CrampetError::new(
            Code::BuildFailed,
            format!(
                "Scheme `{}` built, but no app with bundle id `{}`{built}",
                target.scheme, target.bundle_id
            ),
        )
        .with_hint("Check `targets.ios.bundleId` in crampet.yaml."))
    }

    /// Copies `app` (each file cloned on APFS) into a folder of its own in `apps`: the next build
    /// rewrites, or with `force` deletes, the `DerivedData` it came from (D48). Call it holding the
    /// lock.
    pub(crate) fn clone_app(&self, app: &Path) -> Result<PathBuf, CrampetError> {
        let file_name = app.file_name().unwrap_or_default();
        let folder = self.apps().join(uuid_text());
        let copy = folder.join(file_name);
        std::fs::create_dir_all(&folder)
            .and_then(|()| copy_item(app, &copy))
            .map_err(|error| {
                CrampetError::new(
                    Code::Internal,
                    format!(
                        "Can't copy `{}` for the caller: {error}",
                        file_name.to_string_lossy()
                    ),
                )
            })?;
        Ok(copy)
    }

    pub(crate) fn delete_old_apps(&self, max_age: Duration) {
        let apps = self.apps();
        for name in entry_names(&apps) {
            let copy = apps.join(name);
            if let Some(made) = modification_date(&copy)
                && SystemTime::now()
                    .duration_since(made)
                    .is_ok_and(|age| age > max_age)
            {
                let _ = remove_item(&copy);
            }
        }
    }
}

fn bundle_id(app: &Path) -> Option<String> {
    property_list_string(&app.join("Info.plist"), "CFBundleIdentifier")
}

/// An uppercase UUID, as Foundation's `UUID().uuidString` spells it.
pub(crate) fn uuid_text() -> String {
    uuid::Uuid::new_v4()
        .hyphenated()
        .encode_upper(&mut uuid::Uuid::encode_buffer())
        .to_owned()
}

/// Resolved, with no trailing slash, so every spelling of a folder is one string. As Foundation's
/// `standardizedFileURL.resolvingSymlinksInPath()`: `.` and `..` go first, by name; symlinks
/// resolve when the path exists; and `/private/var`, `/private/tmp` and `/private/etc` lose their
/// `/private`, so checkouts are named as Swift names them.
pub(crate) fn canonical_path(path: &Path) -> String {
    let lexical = lexically_normal(path);
    let resolved = std::fs::canonicalize(&lexical).unwrap_or(lexical);
    let text = resolved.to_string_lossy().into_owned();
    let text = ["/private/var", "/private/tmp", "/private/etc"]
        .iter()
        .find(|prefix| {
            text.strip_prefix(**prefix)
                .is_some_and(|rest| rest.is_empty() || rest.starts_with('/'))
        })
        .map_or(text.clone(), |_| text["/private".len()..].to_owned());
    if text.len() > 1 && text.ends_with('/') {
        text[..text.len() - 1].to_owned()
    } else {
        text
    }
}

fn lexically_normal(path: &Path) -> PathBuf {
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
