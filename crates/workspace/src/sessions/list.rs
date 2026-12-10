//! `SessionListModel.swift`.

use std::sync::Arc;

use crampet_engine::SessionSummary;
use crampet_primitives::CrampetError;
use crampet_projects::Project;

use super::SessionListing;
use crate::step::Step;

/// The sidebar's Sessions section: the open project's sessions, newest first. The view asks for
/// a new read when the window comes back to the front, as runs also start from the CLI.
///
/// A read is split in two, [`read`](Self::read) and [`apply`](Self::apply), so a view can run
/// several at once: a slower, earlier one doesn't overwrite the latest. [`refresh`](Self::refresh)
/// does both.
#[derive(Debug)]
pub struct SessionListModel {
    pub sessions: Vec<SessionSummary>,
    /// Why the last read failed; the list keeps what it had.
    pub failure: Option<CrampetError>,
    listing: Arc<dyn SessionListing>,
    project: Option<Project>,
    /// The latest read asked for.
    generation: u64,
}

/// One read of the sessions, to run away from the model and hand back to `apply`.
#[derive(Debug)]
pub struct SessionsRead {
    generation: u64,
    listing: Arc<dyn SessionListing>,
    project: Project,
}

/// What a [`SessionsRead`] found.
#[derive(Debug)]
pub struct SessionsAnswer {
    generation: u64,
    listed: Result<Vec<SessionSummary>, CrampetError>,
}

impl SessionsRead {
    pub async fn run(self) -> SessionsAnswer {
        SessionsAnswer {
            generation: self.generation,
            listed: self
                .listing
                .sessions(&self.project, SessionListModel::LIMIT)
                .await,
        }
    }
}

impl SessionListModel {
    const LIMIT: usize = 100;

    pub fn new(listing: Arc<dyn SessionListing>) -> Self {
        Self {
            sessions: Vec::new(),
            failure: None,
            listing,
            project: None,
            generation: 0,
        }
    }

    /// Lists the sessions of `project`, which later `refresh` calls list again.
    pub async fn open(&mut self, project: Project) {
        self.begin_open(project).run(self).await;
    }

    pub async fn refresh(&mut self) {
        self.begin_refresh().run(self).await;
    }

    pub fn begin_open(&mut self, project: Project) -> Step<Self> {
        Self::reading(self.opening(project))
    }

    pub fn begin_refresh(&mut self) -> Step<Self> {
        Self::reading(self.read())
    }

    fn reading(read: Option<SessionsRead>) -> Step<Self> {
        match read {
            Some(read) => Step::then(read.run(), Self::apply),
            None => Step::Done,
        }
    }

    /// `open`'s read: the list empties when the project is another.
    pub fn opening(&mut self, project: Project) -> Option<SessionsRead> {
        if self.project.as_ref().map(Project::id) != Some(project.id()) {
            self.sessions.clear();
        }
        self.project = Some(project);
        self.read()
    }

    /// `refresh`'s read; `None` before a project is open.
    pub fn read(&mut self) -> Option<SessionsRead> {
        let project = self.project.clone()?;
        self.generation += 1;
        Some(SessionsRead {
            generation: self.generation,
            listing: Arc::clone(&self.listing),
            project,
        })
    }

    /// Keeps what `answer` found, unless a later read was asked for since.
    pub fn apply(&mut self, answer: SessionsAnswer) {
        if answer.generation != self.generation {
            return;
        }
        match answer.listed {
            Ok(listed) => {
                self.failure = None;
                // An unchanged list isn't assigned, so the sidebar isn't redrawn for nothing.
                if listed != self.sessions {
                    self.sessions = listed;
                }
            }
            Err(error) => self.failure = Some(error),
        }
    }
}
