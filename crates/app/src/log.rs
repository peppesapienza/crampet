//! The app's log file: what goes wrong, for a launch from the Dock or the Start menu where
//! nobody sees stderr (#333). One file in the store, so a scratch `CRAMPET_STORE` has its own.
//!
//! Messages are the ones the app already printed: `CrampetError`s, whose text is redacted where
//! they're made (boundary 7). A session's failure comes with where it was made and its causes
//! (`{error:#}`), redacted of the session's secrets as its events are. Nothing here formats a
//! `Secret<T>`, whose `Debug` shows a placeholder, and no event payload is logged.

use std::fs::{self, File, OpenOptions};
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, PoisonError};

use tracing::level_filters::LevelFilter;
use tracing_subscriber::Layer;
use tracing_subscriber::filter::Targets;
use tracing_subscriber::fmt::MakeWriter;
use tracing_subscriber::layer::SubscriberExt;
use tracing_subscriber::util::SubscriberInitExt;

const FILE: &str = "app.log";
const BACKUP: &str = "app.log.1";

/// Each of the two files holds at most this much, so the log never takes more than twice it. A
/// megabyte is thousands of warnings: this logs what goes wrong, not what happens.
pub const CAP: u64 = 1024 * 1024;

/// Where the log is, under `store`.
pub fn file(store: &Path) -> PathBuf {
    store.join(FILE)
}

/// Starts logging to the file and, as before, to stderr, at the level `CRAMPET_LOG` names, or
/// `warn`: what goes wrong. A log that can't be opened is reported there and the app runs
/// without it. Does nothing the second time.
pub fn init(store: &Path) {
    // Crampet's own crates only: a library's debug lines (reqwest's connections) drown ours.
    let level = Targets::new().with_target(
        "crampet",
        level(std::env::var("CRAMPET_LOG").ok().as_deref()),
    );
    let stderr = tracing_subscriber::fmt::layer()
        .with_writer(io::stderr)
        .with_target(false)
        .with_filter(level.clone());
    let registry = tracing_subscriber::registry().with(stderr);
    match RotatingFile::open(store, CAP) {
        Ok(writer) => {
            let layer = tracing_subscriber::fmt::layer()
                .with_writer(writer)
                .with_ansi(false)
                .with_target(false)
                .with_filter(level);
            registry.with(layer).try_init().ok();
        }
        Err(error) => {
            registry.try_init().ok();
            tracing::warn!("couldn't open the log file in {}: {error}", store.display());
        }
    }
}

/// The level `CRAMPET_LOG` names (as the CLI reads it), else `warn`.
fn level(value: Option<&str>) -> LevelFilter {
    value
        .and_then(|value| value.trim().parse().ok())
        .unwrap_or(LevelFilter::WARN)
}

/// A file that starts over, keeping one backup, instead of passing its cap.
#[derive(Debug, Clone)]
pub struct RotatingFile {
    inner: Arc<Mutex<Inner>>,
}

#[derive(Debug)]
struct Inner {
    folder: PathBuf,
    cap: u64,
    file: File,
    size: u64,
}

impl RotatingFile {
    /// Appends to the log in `store`, which is made when it's not there.
    pub fn open(store: &Path, cap: u64) -> io::Result<Self> {
        fs::create_dir_all(store)?;
        let file = OpenOptions::new()
            .create(true)
            .append(true)
            .open(file(store))?;
        let size = file.metadata()?.len();
        Ok(Self {
            inner: Arc::new(Mutex::new(Inner {
                folder: store.to_path_buf(),
                cap,
                file,
                size,
            })),
        })
    }
}

impl Inner {
    /// The log becomes the backup, which is dropped, and a new log starts.
    fn rotate(&mut self) -> io::Result<()> {
        let backup = self.folder.join(BACKUP);
        // Windows won't rename over a file.
        match fs::remove_file(&backup) {
            Err(error) if error.kind() != io::ErrorKind::NotFound => return Err(error),
            _ => {}
        }
        fs::rename(file(&self.folder), &backup)?;
        self.file = OpenOptions::new()
            .create(true)
            .append(true)
            .open(file(&self.folder))?;
        self.size = 0;
        Ok(())
    }

    /// One record (the formatter writes each event in one call), so a file always ends on a line.
    fn append(&mut self, record: &[u8]) -> io::Result<()> {
        if self.size > 0 && self.size + record.len() as u64 > self.cap {
            self.rotate()?;
        }
        self.file.write_all(record)?;
        self.size += record.len() as u64;
        Ok(())
    }
}

impl Write for RotatingFile {
    fn write(&mut self, record: &[u8]) -> io::Result<usize> {
        self.inner
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .append(record)?;
        Ok(record.len())
    }

    fn flush(&mut self) -> io::Result<()> {
        self.inner
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .file
            .flush()
    }
}

impl<'a> MakeWriter<'a> for RotatingFile {
    type Writer = Self;

    fn make_writer(&'a self) -> Self {
        self.clone()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn scratch(name: &str) -> PathBuf {
        let folder =
            std::env::temp_dir().join(format!("crampet-log-{name}-{}", std::process::id()));
        fs::remove_dir_all(&folder).ok();
        folder
    }

    #[test]
    fn a_full_file_becomes_the_backup_and_a_new_one_starts() {
        // Given a log capped at 100 bytes
        let store = scratch("rotate");
        let mut log = RotatingFile::open(&store, 100).unwrap();

        // When thirty lines are written
        for index in 0..30 {
            log.write_all(format!("line {index:02} ......\n").as_bytes())
                .unwrap();
        }

        // Then the newest whole lines are kept across two files
        let current = fs::read_to_string(file(&store)).unwrap();
        let backup = fs::read_to_string(store.join(BACKUP)).unwrap();
        assert!(current.len() <= 100 && backup.len() <= 100);
        assert!(current.ends_with("line 29 ......\n"));
        // Whole lines, newest last, with only the older ones dropped.
        assert!(backup.lines().all(|line| line.starts_with("line ")));
        assert!(current.starts_with("line ") && backup.len() + current.len() < 30 * 16);
        let kept: Vec<_> = backup.lines().chain(current.lines()).collect();
        assert!(kept.windows(2).all(|pair| pair[0] < pair[1]));
        assert_eq!(fs::read_dir(&store).unwrap().count(), 2);
        fs::remove_dir_all(&store).ok();
    }

    #[test]
    fn a_new_run_appends_to_what_is_there() {
        // Given a log written once
        let store = scratch("append");
        RotatingFile::open(&store, 1000)
            .unwrap()
            .write_all(b"one\n")
            .unwrap();

        // When a second run writes
        RotatingFile::open(&store, 1000)
            .unwrap()
            .write_all(b"two\n")
            .unwrap();

        // Then both lines are there
        assert_eq!(fs::read_to_string(file(&store)).unwrap(), "one\ntwo\n");
        fs::remove_dir_all(&store).ok();
    }

    #[test]
    fn the_level_is_crampet_logs_or_warn() {
        // When / Then `CRAMPET_LOG` picks the level, warn by default
        assert_eq!(level(None), LevelFilter::WARN);
        assert_eq!(level(Some("debug")), LevelFilter::DEBUG);
        assert_eq!(level(Some("loud")), LevelFilter::WARN);
    }

    #[test]
    fn a_warning_lands_in_the_file() {
        // Given a subscriber writing to the file
        let store = scratch("warning");
        let writer = RotatingFile::open(&store, CAP).unwrap();
        let subscriber = tracing_subscriber::fmt()
            .with_writer(writer)
            .with_ansi(false)
            .with_target(false)
            .finish();

        // When a warning and a debug line are logged
        tracing::subscriber::with_default(subscriber, || {
            tracing::warn!("couldn't save {}: disk full", "app.json");
            tracing::debug!("not kept");
        });

        // Then only the warning is written
        let text = fs::read_to_string(file(&store)).unwrap();
        assert!(
            text.contains("WARN couldn't save app.json: disk full"),
            "{text}"
        );
        assert!(!text.contains("not kept") && !text.contains('\r'));
        fs::remove_dir_all(&store).ok();
    }
}
