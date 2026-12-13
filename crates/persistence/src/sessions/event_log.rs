//! A session's `events.ndjson`.

use std::fmt;
use std::fs::{self, File, OpenOptions};
use std::io::{Seek, SeekFrom, Write};
use std::marker::PhantomData;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::SystemTime;

use crampet_primitives::error::Code;
use crampet_primitives::json::{self, Slashes};
use crampet_primitives::wire::iso8601;
use crampet_primitives::{CrampetError, SecretRedaction};
use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};
use tracing::debug;

/// An event a session writes to its log. It redacts itself: it knows which of its strings are
/// free text a secret's value can reach, and the log redacts every event it appends, so none is
/// written without it (boundary 7).
pub trait LoggedEvent: Serialize + DeserializeOwned + Send {
    /// With the value of each secret shown as `${secrets.NAME}` wherever it can appear, like
    /// `Snapshot::redacting`.
    #[must_use]
    fn redacting_secrets(&self, redaction: &SecretRedaction) -> Self;
}

/// One line of the log (D42): its number (from 1, so also its line number), when it was
/// appended, to the second, and the event.
#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(bound = "E: DeserializeOwned")]
pub struct Entry<E> {
    pub seq: u64,
    #[serde(with = "iso8601")]
    pub at: SystemTime,
    pub event: E,
}

/// A session's `events.ndjson`: append-only, one JSON object per line, the source of truth for
/// the session (docs/02-architecture.md §5): `{"seq":1,"at":"2026-10-14T09:12:00Z","event":{…}}`.
///
/// One writer per session. A line is written in one call, so a crash leaves at most a torn last
/// line, which reading ignores and reopening cuts off. Lines aren't synced one by one (a power
/// cut may lose the last few); `close` syncs.
pub struct EventLog<E> {
    path: PathBuf,
    state: Mutex<State>,
    event: PhantomData<fn(E) -> E>,
}

struct State {
    /// `None` once closed.
    file: Option<File>,
    /// Values to redact from every event; let go of on `close`.
    redaction: SecretRedaction,
    seq: u64,
    /// Where the next line starts: a failed append is cut back to it.
    end: u64,
}

impl<E: LoggedEvent> EventLog<E> {
    /// Opens the log at `path` to append to it, creating it and its folder if needed. A torn
    /// last line, left by a crash, is cut off; numbering goes on from the last whole line.
    /// `STORAGE_FAILED` when it can't be opened or its last line isn't an entry.
    pub fn open(
        path: impl Into<PathBuf>,
        redaction: SecretRedaction,
    ) -> Result<Self, CrampetError> {
        let path = path.into();
        let lines = storing("open", &path, || {
            if !path.exists() {
                if let Some(parent) = path.parent() {
                    fs::create_dir_all(parent)?;
                }
                File::create(&path)?;
            }
            Lines::read(&path)
        })?;
        let seq = if lines.whole.is_empty() {
            1
        } else {
            lines.entry::<EntryNumber>(&path, lines.whole.len())?.seq + 1
        };
        let end = lines.whole_length;
        let file = storing("open", &path, || {
            let mut file = OpenOptions::new().write(true).open(&path)?;
            file.set_len(end)?;
            file.seek(SeekFrom::Start(end))?;
            Ok(file)
        })?;
        debug!(path = %path.display(), entries = seq - 1, "event log opened");
        Ok(Self {
            path,
            state: Mutex::new(State {
                file: Some(file),
                redaction,
                seq,
                end,
            }),
            event: PhantomData,
        })
    }

    pub fn path(&self) -> &Path {
        &self.path
    }

    /// `text` with the secrets every event is redacted of: for a log line about the session.
    pub fn redacting(&self, text: &str) -> String {
        let state = self
            .state
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        state.redaction.redacting(text)
    }

    /// Appends `event`, redacted, as the next line, and returns the entry as a replay reads it
    /// (its time to the second), so what's shown live is what a replay shows.
    /// `STORAGE_FAILED` when it can't be written (nothing of it stays in the log) or the log is
    /// closed; `INTERNAL` when the event can't be encoded or decoded back.
    pub fn append(&self, event: &E, at: SystemTime) -> Result<Entry<E>, CrampetError> {
        let mut state = self
            .state
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        let State {
            file,
            redaction,
            seq,
            end,
        } = &mut *state;
        let Some(file) = file else {
            return Err(CrampetError::new(
                Code::StorageFailed,
                format!("The event log {} is closed", self.path.display()),
            ));
        };
        let encoded = json::to_string(&event.redacting_secrets(redaction), Slashes::Plain)
            .map_err(|error| error.to_string())
            .and_then(|event| {
                let mut line = format!(r#"{{"seq":{seq},"at":"{}","event":"#, iso8601::format(at))
                    .into_bytes();
                line.extend_from_slice(event.as_bytes());
                line.push(b'}');
                let entry: Entry<E> =
                    serde_json::from_slice(&line).map_err(|error| error.to_string())?;
                Ok((line, entry))
            });
        let (mut line, entry) = encoded.map_err(|error| {
            CrampetError::new(
                Code::Internal,
                format!(
                    "Couldn't encode event {seq} of {}: {error}",
                    self.path.display()
                ),
            )
        })?;
        line.push(b'\n');
        if let Err(error) = file.write_all(&line) {
            // Leave no part of the line, or the next append would follow a torn line.
            let _ = file
                .set_len(*end)
                .and_then(|()| file.seek(SeekFrom::Start(*end)));
            return Err(storage_failed("append to", &self.path, error));
        }
        *seq += 1;
        *end += line.len() as u64;
        Ok(entry)
    }

    /// Syncs the log to disk and closes it; appending afterwards fails.
    pub fn close(&self) -> Result<(), CrampetError> {
        let mut state = self
            .state
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        let Some(file) = state.file.take() else {
            return Ok(());
        };
        state.redaction = SecretRedaction::none();
        debug!(path = %self.path.display(), entries = state.seq - 1, "event log closed");
        storing("close", &self.path, || file.sync_all())
    }

    /// The entries of the log at `path` from number `seq` on, in order. A torn last line (being
    /// written, or left by a crash) isn't one. `STORAGE_FAILED` when the log can't be read, or a
    /// whole line from `seq` on isn't the entry its position says.
    pub fn entries(path: &Path, from: u64) -> Result<Vec<Entry<E>>, CrampetError> {
        let lines = storing("read", path, || Lines::read(path))?;
        let first = usize::try_from(from.max(1)).unwrap_or(usize::MAX);
        (first..=lines.whole.len())
            .map(|number| lines.entry::<Entry<E>>(path, number))
            .collect()
    }
}

/// Shows the log's file, never the secrets it redacts.
impl<E> fmt::Debug for EventLog<E> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "EventLog({})", self.path.display())
    }
}

#[track_caller]
fn storage_failed(action: &str, path: &Path, error: std::io::Error) -> CrampetError {
    CrampetError::new(
        Code::StorageFailed,
        format!(
            "Couldn't {action} the event log {}: {error}",
            path.display()
        ),
    )
    .with_source(error)
}

fn storing<T>(
    action: &str,
    path: &Path,
    operation: impl FnOnce() -> std::io::Result<T>,
) -> Result<T, CrampetError> {
    operation().map_err(|error| storage_failed(action, path, error))
}

/// A line of the log: an entry, numbered.
trait Numbered: DeserializeOwned {
    fn seq(&self) -> u64;
}

impl<E: DeserializeOwned> Numbered for Entry<E> {
    fn seq(&self) -> u64 {
        self.seq
    }
}

/// Just an entry's number, read without decoding its event.
#[derive(Deserialize)]
struct EntryNumber {
    seq: u64,
}

impl Numbered for EntryNumber {
    fn seq(&self) -> u64 {
        self.seq
    }
}

/// A log file's whole lines, each without its newline. After them comes nothing, or a line
/// that was being written.
struct Lines {
    whole: Vec<Vec<u8>>,
    /// The bytes the whole lines take, newlines included.
    whole_length: u64,
}

impl Lines {
    fn read(path: &Path) -> std::io::Result<Self> {
        let data = fs::read(path)?;
        let mut parts: Vec<Vec<u8>> = data
            .split(|byte| *byte == b'\n')
            .map(<[u8]>::to_vec)
            .collect();
        let torn = parts.pop().map_or(0, |part| part.len());
        Ok(Self {
            whole: parts,
            whole_length: (data.len() - torn) as u64,
        })
    }

    /// Line `number` (from 1), which must be the entry numbered so.
    fn entry<L: Numbered>(&self, path: &Path, number: usize) -> Result<L, CrampetError> {
        let line: L = serde_json::from_slice(&self.whole[number - 1]).map_err(|error| {
            CrampetError::new(
                Code::StorageFailed,
                format!(
                    "Line {number} of {} isn't an event: {error}",
                    path.display()
                ),
            )
        })?;
        if line.seq() != number as u64 {
            return Err(CrampetError::new(
                Code::StorageFailed,
                format!(
                    "Line {number} of {} is numbered {}",
                    path.display(),
                    line.seq()
                ),
            )
            .with_hint("An event log is only appended to by its session; was it edited?"));
        }
        Ok(line)
    }
}
