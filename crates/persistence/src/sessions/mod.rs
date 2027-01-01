//! Where sessions keep their event log and evidence.

pub mod event_log;
mod evidence;
mod frames;
pub mod lock;
mod snapshot_file;
mod trace;

use std::path::{Path, PathBuf};

use crampet_primitives::{ProjectId, SessionId};

pub use evidence::Artifact;
pub use frames::{FrameTrack, TrackedFrame};

/// Where sessions keep their event log and evidence (docs/02-architecture.md §5):
/// `projects/<projectId>/sessions/<sessionId>/` under the store's location, or
/// `<directory>/<sessionId>/` when `--artifacts-dir` redirects them (CI uploads that directory).
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct SessionStore {
    layout: Layout,
}

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
enum Layout {
    /// The machine's store (`crate::store::default_location`).
    Store(PathBuf),
    /// A directory of sessions, whatever their project.
    Redirected(PathBuf),
}

impl SessionStore {
    /// Sessions under the store at `location`, which also holds `crampet.sqlite`.
    pub fn new(location: impl Into<PathBuf>) -> Self {
        Self {
            layout: Layout::Store(location.into()),
        }
    }

    /// Sessions directly in `directory`, for `--artifacts-dir`.
    pub fn redirected_to(directory: impl Into<PathBuf>) -> Self {
        Self {
            layout: Layout::Redirected(directory.into()),
        }
    }

    /// The folder of `session`, a session of `project`. Nothing is created until it's written to.
    pub fn folder(&self, session: &SessionId, project: &ProjectId) -> SessionFolder {
        let parent = match &self.layout {
            Layout::Store(location) => location
                .join("projects")
                .join(project.as_str())
                .join("sessions"),
            Layout::Redirected(directory) => directory.clone(),
        };
        SessionFolder::new(parent.join(session.to_string()))
    }
}

/// One session's folder: its event log, its lock, its trace and its `artifacts/`.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct SessionFolder {
    pub path: PathBuf,
}

impl SessionFolder {
    pub fn new(path: impl Into<PathBuf>) -> Self {
        Self { path: path.into() }
    }

    pub fn path(&self) -> &Path {
        &self.path
    }

    /// The append-only event log, the source of truth for the session (`EventLog`).
    pub fn events(&self) -> PathBuf {
        self.path.join("events.ndjson")
    }

    /// Screenshots, snapshots, crash reports and other evidence, named by D30 for a run.
    pub fn artifacts(&self) -> PathBuf {
        self.path.join("artifacts")
    }

    /// The lock its writer holds while the session can write its log (`SessionLock`).
    pub fn lock(&self) -> PathBuf {
        self.path.join("session.lock")
    }

    /// An authoring session's `InteractionTrace`, as `AgentTools` recorded it: redacted already
    /// (boundary 7), and what synthesis and healing read back.
    pub fn trace(&self) -> PathBuf {
        self.path.join("trace.json")
    }

    /// A heal session's `HealProposal`, written once (ADR-0021).
    pub fn proposal(&self) -> PathBuf {
        self.path.join("proposal.json")
    }

    /// What was decided about that proposal.
    pub fn decision(&self) -> PathBuf {
        self.path.join("decision.json")
    }
}
