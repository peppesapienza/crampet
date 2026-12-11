//! What the tests share: temporary folders, expectations and a probe for settled work.
#![allow(dead_code, reason = "each test binary uses some of the support")]

use std::fs;
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use crampet_persistence::SessionLock;
use crampet_persistence::lock::State;
use crampet_primitives::CrampetError;
use crampet_primitives::error::Code;

/// A new, empty folder, removed when dropped.
pub struct TemporaryFolder(PathBuf);

impl TemporaryFolder {
    pub fn new() -> Self {
        let folder =
            std::env::temp_dir().join(format!("PersistenceTests-{}", uuid::Uuid::new_v4()));
        fs::create_dir_all(&folder).unwrap();
        // Resolved, so paths compare with what the code under test resolves.
        Self(fs::canonicalize(&folder).unwrap())
    }

    pub fn path(&self) -> &Path {
        &self.0
    }

    pub fn join(&self, path: &str) -> PathBuf {
        self.0.join(path)
    }
}

impl Drop for TemporaryFolder {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

/// The paths of the files under `folder`, relative to it with `/`, sorted.
pub fn file_paths(folder: &Path) -> Vec<String> {
    fn walk(folder: &Path, prefix: &str, out: &mut Vec<String>) {
        let Ok(entries) = fs::read_dir(folder) else {
            return;
        };
        for entry in entries.flatten() {
            let name = format!("{prefix}{}", entry.file_name().to_string_lossy());
            if entry.file_type().unwrap().is_dir() {
                walk(&entry.path(), &format!("{name}/"), out);
            } else {
                out.push(name);
            }
        }
    }
    let mut paths = Vec::new();
    walk(folder, "", &mut paths);
    paths.sort();
    paths
}

/// Expects `result` to be a `CrampetError` with `code`.
#[track_caller]
pub fn expect_code<T: std::fmt::Debug>(code: Code, result: Result<T, CrampetError>) {
    match result {
        Ok(value) => panic!("expected {code}, got {value:?}"),
        Err(error) => assert_eq!(error.code, code, "{error:?}"),
    }
}

/// The lock's state once a process being forked elsewhere lets go of its copy of the
/// descriptor: until it execs, a forked child holds one, and the lock reads `Held`.
pub async fn settled_probe(path: &Path) -> State {
    let mut state = SessionLock::probe(path);
    for _ in 0..150 {
        if state != State::Held {
            break;
        }
        tokio::time::sleep(Duration::from_millis(20)).await;
        state = SessionLock::probe(path);
    }
    state
}

/// `Date(timeIntervalSince1970:)`, for the whole seconds the tests use.
pub fn since_1970(seconds: f64) -> SystemTime {
    UNIX_EPOCH + Duration::from_secs_f64(seconds)
}

/// `Date(timeIntervalSinceReferenceDate:)`, to the nanosecond.
pub fn since_reference(seconds: f64) -> SystemTime {
    UNIX_EPOCH + Duration::from_hours(271_752) + Duration::from_secs_f64(seconds)
}

/// Writes `text` to `file`, creating its folder.
pub fn write(text: &str, file: &Path) {
    fs::create_dir_all(file.parent().unwrap()).unwrap();
    fs::write(file, text).unwrap();
}
