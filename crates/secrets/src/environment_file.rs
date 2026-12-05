use std::collections::BTreeMap;
use std::fmt;
use std::fs;
use std::io::{self, Write};
use std::path::{Path, PathBuf};

use crampet_primitives::CrampetError;
use crampet_primitives::error::Code;
use crampet_projects::config::Environment;

use crate::contents::{Contents, is_newline};

/// An environment's local values, `.crampet/env/<name>.env` (D40): dotenv `NAME=value` lines (see
/// `contents`) named as the env vars a pipeline sets: `TEST_USER_EMAIL=…` gives
/// `${vars.TEST_USER_EMAIL}`, `SECRET_TEST_USER_PASSWORD=…` gives `${secrets.TEST_USER_PASSWORD}`.
///
/// - Never committed: written owner-only, with `env/*.env` in `.crampet/.gitignore`.
/// - Every entry must be declared by the environment in `crampet.yaml`, so a typo is an error
///   rather than a value nobody reads.
/// - Read afresh on every lookup. Holds no values, only where the file is and what it may hold.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct EnvironmentFile {
    pub name: String,
    /// `.crampet/env/<name>.env`. It may not exist: then it has no values.
    pub path: PathBuf,
    /// The names the file may hold.
    pub declaration: Environment,
}

/// The names of the variables and the secrets a file sets, never their values.
#[derive(Clone, Debug, PartialEq, Eq, Default)]
pub struct Names {
    pub variables: Vec<String>,
    pub secrets: Vec<String>,
}

/// What marks an entry, or an env var, as a secret: `SECRET_<NAME>` holds `${secrets.NAME}`.
pub const SECRET_PREFIX: &str = "SECRET_";

/// The `.gitignore` line that keeps every environment's file out of git.
const IGNORED: &str = "env/*.env";

impl EnvironmentFile {
    /// `directory` is the project's `.crampet` folder; `name` an environment `crampet.yaml`
    /// declares, as `declaration`.
    pub fn new(directory: &Path, name: impl Into<String>, declaration: Environment) -> Self {
        let name = name.into();
        let path = directory.join("env").join(format!("{name}.env"));
        Self {
            name,
            path,
            declaration,
        }
    }

    /// Where the file of the environment `name` is, under `.crampet/`: `env/<name>.env`, with `/`
    /// on every OS, as messages show it.
    pub fn path_of(name: &str) -> String {
        format!("env/{name}.env")
    }

    /// The value of every variable the file sets. Fails with `CONFIG_INVALID` when the file isn't
    /// dotenv or holds a name the environment doesn't declare.
    pub fn variables(&self) -> Result<BTreeMap<String, String>, CrampetError> {
        let mut set = self.contents()?.set();
        set.retain(|name, _| !name.starts_with(SECRET_PREFIX));
        Ok(set)
    }

    /// The names of the variables and the secrets the file sets, never their values.
    pub fn names(&self) -> Result<Names, CrampetError> {
        let (secrets, variables): (Vec<String>, Vec<String>) = self
            .contents()?
            .set()
            .into_keys()
            .partition(|name| name.starts_with(SECRET_PREFIX));
        Ok(Names {
            variables,
            secrets: secrets
                .iter()
                .map(|name| dropping_secret_prefix(name).to_owned())
                .collect(),
        })
    }

    pub(crate) fn secret(&self, name: &str) -> Result<Option<String>, CrampetError> {
        Ok(self
            .contents()?
            .set()
            .remove(&format!("{SECRET_PREFIX}{name}")))
    }

    /// Adds the entries of the dotenv file at `source` (a pipeline's env file, a teammate's
    /// copy), replacing those with the same names. An empty value is unset: skipped, and it
    /// doesn't replace a value already here. Writes the file owner-only (0600 on Unix) and adds
    /// `env/*.env` to `.crampet/.gitignore` if needed. Returns the names imported, as the file
    /// writes them (`SECRET_` for a secret).
    ///
    /// Fails with `INVALID_ARGS` when there's no file at `source`; `CONFIG_INVALID` when either
    /// file isn't dotenv or holds a name the environment doesn't declare. Then nothing is
    /// imported.
    pub fn import_values(&self, source: &Path) -> Result<Vec<String>, CrampetError> {
        let Some(text) = read(source)? else {
            return Err(CrampetError::new(
                Code::InvalidArguments,
                format!("No file at {}", source.display()),
            ));
        };
        let file_name = source
            .file_name()
            .map_or_else(String::new, |name| name.to_string_lossy().into_owned());
        // A BTreeMap, so in name order, as Swift sorts them.
        let imported: Vec<(String, String)> = self
            .contents_of(&text, &file_name)?
            .set()
            .into_iter()
            .collect();
        self.write(&self.contents()?.text_setting(&imported))?;
        Ok(imported.into_iter().map(|(name, _)| name).collect())
    }

    fn contents(&self) -> Result<Contents, CrampetError> {
        let text = read(&self.path)?.unwrap_or_default();
        self.contents_of(&text, &format!(".crampet/{}", Self::path_of(&self.name)))
    }

    /// `text` as dotenv, with every entry one the environment declares.
    fn contents_of(&self, text: &str, source: &str) -> Result<Contents, CrampetError> {
        let contents = Contents::new(text, source)?;
        for entry in &contents.entries {
            let is_secret = entry.name.starts_with(SECRET_PREFIX);
            let declared = if is_secret {
                &self.declaration.secrets
            } else {
                &self.declaration.vars
            };
            let name = dropping_secret_prefix(&entry.name);
            if declared.iter().any(|declared| declared == name) {
                continue;
            }
            let list = if is_secret { "secrets" } else { "vars" };
            return Err(CrampetError::new(
                Code::ConfigInvalid,
                format!(
                    "{source}:{}: {} isn't one of `{}`'s {list} in crampet.yaml",
                    entry.line + 1,
                    entry.name,
                    self.name
                ),
            )
            .with_hint(format!(
                "Add {name} to `environments.{}.{list}`, or remove the line",
                self.name
            )));
        }
        Ok(contents)
    }

    /// Replaces the file with `text`, atomically and owner-only from the start, after making
    /// sure git ignores it.
    fn write(&self, text: &str) -> Result<(), CrampetError> {
        let failed = |error: io::Error| {
            CrampetError::new(
                Code::Internal,
                format!("Couldn't write {}: {error}", self.path.display()),
            )
        };
        let folder = self.path.parent().unwrap_or(Path::new("."));
        fs::create_dir_all(folder).map_err(failed)?;
        Self::ignore(folder.parent().unwrap_or(Path::new(".")))?;
        replace(&self.path, text, true).map_err(failed)
    }

    /// Adds `env/*.env` to `.crampet/.gitignore`, creating it with the documented `local/` too.
    /// `crampet init` calls it too, so a project's environment files are ignored from the start.
    /// `directory` is the project's `.crampet` folder. Fails with `INTERNAL` when `.gitignore`
    /// can't be read or written.
    pub fn ignore(directory: &Path) -> Result<(), CrampetError> {
        let gitignore = directory.join(".gitignore");
        let text = read(&gitignore)?;
        if let Some(text) = &text {
            let mut lines = text
                .split(is_newline)
                .map(|line| line.trim_matches(|c: char| c.is_whitespace()));
            if lines.any(|line| line == IGNORED || line == format!("/{IGNORED}")) {
                return Ok(());
            }
        }
        let updated = match text {
            Some(text) => {
                let separator = if text.is_empty() || text.ends_with('\n') {
                    ""
                } else {
                    "\n"
                };
                format!("{text}{separator}{IGNORED}\n")
            }
            None => format!("local/\n{IGNORED}\n"),
        };
        replace(&gitignore, &updated, false).map_err(|error| {
            CrampetError::new(
                Code::Internal,
                format!("Couldn't write {}: {error}", gitignore.display()),
            )
        })
    }
}

impl fmt::Display for EnvironmentFile {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "EnvironmentFile({})", self.path.display())
    }
}

/// The name a `SECRET_<NAME>` entry or env var is for; the name itself without the prefix.
pub(crate) fn dropping_secret_prefix(name: &str) -> &str {
    name.strip_prefix(SECRET_PREFIX).unwrap_or(name)
}

/// The text of the file at `path`, read as bytes and decoded as UTF-8; `None` when there's none.
fn read(path: &Path) -> Result<Option<String>, CrampetError> {
    let failed = |message: String| {
        CrampetError::new(
            Code::Internal,
            format!("Couldn't read {}: {message}", path.display()),
        )
    };
    match fs::read(path) {
        Ok(bytes) => String::from_utf8(bytes)
            .map(Some)
            .map_err(|_| failed("it isn't UTF-8".to_owned())),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(None),
        Err(error) => Err(failed(error.to_string())),
    }
}

/// Writes `text` to a temporary file next to `path`, then renames it over `path`, so a reader
/// sees the old file or the new one. `owner_only` creates it 0600 on Unix, before any byte is
/// written; a rename keeps the new file's permissions. Windows has no mode bits: the file
/// inherits its folder's ACL.
fn replace(path: &Path, text: &str, owner_only: bool) -> io::Result<()> {
    let folder = path.parent().unwrap_or(Path::new("."));
    let name = path
        .file_name()
        .map_or_else(String::new, |name| name.to_string_lossy().into_owned());
    let temporary = folder.join(format!(
        ".{name}.{}",
        uuid::Uuid::new_v4().hyphenated().to_string().to_uppercase()
    ));
    let written = (|| {
        let mut options = fs::OpenOptions::new();
        options.write(true).create_new(true);
        #[cfg(unix)]
        if owner_only {
            use std::os::unix::fs::OpenOptionsExt;
            options.mode(0o600);
        }
        #[cfg(not(unix))]
        let _ = owner_only;
        let mut file = options.open(&temporary)?;
        file.write_all(text.as_bytes())?;
        file.sync_all()?;
        drop(file);
        fs::rename(&temporary, path)
    })();
    if written.is_err() {
        let _ = fs::remove_file(&temporary);
    }
    written
}
