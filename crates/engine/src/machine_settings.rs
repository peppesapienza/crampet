//! What this machine's user has set for Crampet, in `settings.json` in
//! the store, read by the app and the CLI alike.

use std::fs::{self, File, OpenOptions};
use std::io::{self, ErrorKind, Write as _};
use std::path::{Path, PathBuf};

use crampet_primitives::CrampetError;
use crampet_primitives::error::Code;
use fs4::FileExt;
use serde::{Deserialize, Serialize};

/// Not a project's (those are `crampet.yaml`). A missing file is the defaults; unknown keys are
/// dropped, so an older Crampet drops what a newer one wrote.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct MachineSettings {
    /// The `claude` executable to use instead of the one found on `PATH`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) claude_path: Option<String>,
    /// The `CLAUDE_CONFIG_DIR` agents run with; `None` is the user's own `~/.claude` (ADR-0017).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) claude_config_directory: Option<String>,
    /// In the order they were added; `None` so a file without them still decodes.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) agent_variables: Option<Vec<AgentVariableSetting>>,
    /// Whether drivers are kept running between runs, by the app (ADR-0019) and by the background
    /// service (ADR-0020); `None` is on.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) keep_simulator_ready: Option<bool>,
}

/// An agent variable set in Crampet (ADR-0017). A secret's value is in the Keychain, not here.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct AgentVariableSetting {
    pub(crate) name: String,
    /// `None` for a secret.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) value: Option<String>,
    pub(crate) secret: bool,
}

impl MachineSettings {
    /// `STORAGE_FAILED` when the file exists but can't be read.
    pub(crate) fn read(file: &Path) -> Result<Self, CrampetError> {
        let data = match fs::read(file) {
            Ok(data) => data,
            Err(error) if error.kind() == ErrorKind::NotFound => return Ok(Self::default()),
            Err(error) => {
                return Err(CrampetError::new(
                    Code::StorageFailed,
                    format!("Can't read {}: {error}", file.display()),
                ));
            }
        };
        serde_json::from_slice(&data).map_err(|error| {
            CrampetError::new(
                Code::StorageFailed,
                format!("{} isn't valid settings: {error}", file.display()),
            )
            .with_hint("Fix it, or delete it to go back to the defaults")
        })
    }

    /// Reads the file, applies `change` and writes it back while holding a lock on a file beside
    /// it, so the app and the CLI changing different settings at once don't undo each other.
    /// `STORAGE_FAILED` when the file can't be read, locked or written.
    pub(crate) fn update(file: &Path, change: impl FnOnce(&mut Self)) -> Result<(), CrampetError> {
        let lock_file = lock_path(file);
        let lock = file
            .parent()
            .map_or(Ok(()), fs::create_dir_all)
            .and_then(|()| {
                OpenOptions::new()
                    .create(true)
                    .truncate(false)
                    .read(true)
                    .write(true)
                    .open(&lock_file)
            })
            .and_then(|lock| FileExt::lock(&lock).map(|()| lock))
            .map_err(|_| {
                CrampetError::new(
                    Code::StorageFailed,
                    format!("Can't lock {}", file.display()),
                )
            })?;
        let mut settings = Self::read(file)?;
        change(&mut settings);
        let written = settings.write(file);
        // Closing the file releases the lock too.
        let _ = FileExt::unlock(&lock);
        written
    }

    pub(crate) fn claude_executable(&self) -> Option<PathBuf> {
        self.claude_path.as_ref().map(PathBuf::from)
    }

    pub(crate) fn config_directory(&self) -> Option<PathBuf> {
        self.claude_config_directory.as_ref().map(PathBuf::from)
    }

    /// As Foundation's `JSONEncoder` with `.prettyPrinted, .sortedKeys` writes it, so the Swift
    /// build and this one write the same file.
    fn write(&self, file: &Path) -> Result<(), CrampetError> {
        let failed = |error: io::Error| {
            CrampetError::new(
                Code::StorageFailed,
                format!("Can't write {}: {error}", file.display()),
            )
        };
        let mut value = serde_json::to_value(self)
            .map_err(io::Error::other)
            .map_err(failed)?;
        // The maps keep insertion order (GPUI turns on `preserve_order`), so sort as Swift does.
        value.sort_all_objects();
        let mut text = Vec::new();
        let mut serializer =
            serde_json::Serializer::with_formatter(&mut text, FoundationPretty::default());
        serde::Serialize::serialize(&value, &mut serializer)
            .map_err(io::Error::other)
            .map_err(failed)?;
        // Atomic, as `.atomic` writes it: a reader never sees half a file.
        let temporary = file.with_extension("json.tmp");
        (|| {
            let mut out = File::create(&temporary)?;
            out.write_all(&text)?;
            out.sync_all()?;
            fs::rename(&temporary, file)
        })()
        .map_err(failed)
    }
}

fn lock_path(file: &Path) -> PathBuf {
    let mut name = file.file_name().unwrap_or_default().to_owned();
    name.push(".lock");
    file.with_file_name(name)
}

/// Foundation's `.prettyPrinted`: two-space indents, `" : "` after a key, an empty object or array
/// as its brackets around an empty line, and `/` escaped.
#[derive(Default)]
struct FoundationPretty {
    indent: usize,
    has_value: bool,
}

impl FoundationPretty {
    fn newline<W: ?Sized + io::Write>(&self, writer: &mut W) -> io::Result<()> {
        writer.write_all(b"\n")?;
        for _ in 0..self.indent {
            writer.write_all(b"  ")?;
        }
        Ok(())
    }

    fn begin<W: ?Sized + io::Write>(&mut self, writer: &mut W, bracket: &[u8]) -> io::Result<()> {
        self.indent += 1;
        self.has_value = false;
        writer.write_all(bracket)
    }

    fn end<W: ?Sized + io::Write>(&mut self, writer: &mut W, bracket: &[u8]) -> io::Result<()> {
        self.indent -= 1;
        if !self.has_value {
            writer.write_all(b"\n")?;
        }
        self.newline(writer)?;
        writer.write_all(bracket)
    }

    fn item<W: ?Sized + io::Write>(&self, writer: &mut W, first: bool) -> io::Result<()> {
        if !first {
            writer.write_all(b",")?;
        }
        self.newline(writer)
    }
}

impl serde_json::ser::Formatter for FoundationPretty {
    fn begin_array<W: ?Sized + io::Write>(&mut self, writer: &mut W) -> io::Result<()> {
        self.begin(writer, b"[")
    }

    fn end_array<W: ?Sized + io::Write>(&mut self, writer: &mut W) -> io::Result<()> {
        self.end(writer, b"]")
    }

    fn begin_array_value<W: ?Sized + io::Write>(
        &mut self,
        writer: &mut W,
        first: bool,
    ) -> io::Result<()> {
        self.item(writer, first)
    }

    fn end_array_value<W: ?Sized + io::Write>(&mut self, _writer: &mut W) -> io::Result<()> {
        self.has_value = true;
        Ok(())
    }

    fn begin_object<W: ?Sized + io::Write>(&mut self, writer: &mut W) -> io::Result<()> {
        self.begin(writer, b"{")
    }

    fn end_object<W: ?Sized + io::Write>(&mut self, writer: &mut W) -> io::Result<()> {
        self.end(writer, b"}")
    }

    fn begin_object_key<W: ?Sized + io::Write>(
        &mut self,
        writer: &mut W,
        first: bool,
    ) -> io::Result<()> {
        self.item(writer, first)
    }

    fn begin_object_value<W: ?Sized + io::Write>(&mut self, writer: &mut W) -> io::Result<()> {
        writer.write_all(b" : ")
    }

    fn end_object_value<W: ?Sized + io::Write>(&mut self, _writer: &mut W) -> io::Result<()> {
        self.has_value = true;
        Ok(())
    }

    fn write_string_fragment<W: ?Sized + io::Write>(
        &mut self,
        writer: &mut W,
        fragment: &str,
    ) -> io::Result<()> {
        writer.write_all(fragment.replace('/', "\\/").as_bytes())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn store() -> PathBuf {
        let folder =
            std::env::temp_dir().join(format!("crampet-settings-{}", uuid::Uuid::new_v4()));
        fs::create_dir_all(&folder).unwrap();
        folder.join("settings.json")
    }

    /// `MachineSettingsTests.aMissingFileIsTheDefaults`.
    #[test]
    fn a_missing_file_is_the_defaults() {
        assert_eq!(
            MachineSettings::read(&store()).unwrap(),
            MachineSettings::default()
        );
    }

    /// `MachineSettingsTests.updatingCreatesTheFileAndKeepsTheChange`, and the file as the Swift
    /// build writes it.
    #[test]
    fn updating_creates_the_file_and_keeps_the_change() {
        let file = store().parent().unwrap().join("store/settings.json");
        MachineSettings::update(&file, |settings| {
            settings.claude_path = Some("/usr/local/bin/claude".to_owned());
        })
        .unwrap();
        assert_eq!(
            MachineSettings::read(&file).unwrap().claude_path.as_deref(),
            Some("/usr/local/bin/claude")
        );
        assert_eq!(
            fs::read_to_string(&file).unwrap(),
            "{\n  \"claudePath\" : \"\\/usr\\/local\\/bin\\/claude\"\n}"
        );
        MachineSettings::update(&file, |settings| settings.claude_path = None).unwrap();
        assert_eq!(MachineSettings::read(&file).unwrap().claude_path, None);
    }

    /// Sorted as `.sortedKeys` writes them, not in the struct's order.
    #[test]
    fn the_file_s_keys_are_sorted() {
        let file = store();
        MachineSettings::update(&file, |settings| {
            settings.claude_path = Some("claude".to_owned());
            settings.claude_config_directory = Some("config".to_owned());
        })
        .unwrap();
        assert_eq!(
            fs::read_to_string(&file).unwrap(),
            "{\n  \"claudeConfigDirectory\" : \"config\",\n  \"claudePath\" : \"claude\"\n}"
        );
    }

    /// `MachineSettingsTests.updatesFromSeveralTasksLeaveAReadableFile`.
    #[test]
    fn updates_from_several_tasks_leave_a_readable_file() {
        let file = store();
        std::thread::scope(|scope| {
            for number in 0..20 {
                let file = &file;
                scope.spawn(move || {
                    MachineSettings::update(file, |settings| {
                        settings.claude_path = Some(format!("/claude/{number}"));
                    })
                    .unwrap();
                });
            }
        });
        let read = MachineSettings::read(&file).unwrap();
        assert!(read.claude_path.unwrap().starts_with("/claude/"));
    }
}
