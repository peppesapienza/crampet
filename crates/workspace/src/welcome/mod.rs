//! `Workspace/Welcome`: the recent projects, the doctor and the init wizard.

mod doctor;
mod init;

use std::path::Path;
use std::sync::Arc;

use async_trait::async_trait;
use crampet_engine::doctor::Check;
use crampet_primitives::CrampetError;
use crampet_projects::{AppTarget, KnownProject, Project, ProjectDescriptor};
use tokio::sync::mpsc;

pub use doctor::DoctorModel;

use crate::step::Step;
pub use init::{InitPhase, InitProjectModel};

/// Whether this machine has what Crampet needs: `Engine::doctor`, whose `DoctorRun` the app
/// forwards into a [`DoctorChecks`].
pub trait Doctoring: Send + Sync + std::fmt::Debug {
    fn doctor(&self) -> DoctorChecks;
}

/// A doctor's checks as they finish; dropping it stops them.
#[derive(Debug)]
pub struct DoctorChecks {
    receiver: mpsc::UnboundedReceiver<Check>,
}

impl DoctorChecks {
    /// A refused send means the reader dropped the checks.
    pub fn channel() -> (mpsc::UnboundedSender<Check>, Self) {
        let (sender, receiver) = mpsc::unbounded_channel();
        (sender, Self { receiver })
    }

    /// The next check to finish; `None` after the last.
    pub async fn next(&mut self) -> Option<Check> {
        self.receiver.recv().await
    }
}

/// The projects this machine has opened, which the app lists in Welcome:
/// `Engine::recent_projects`.
#[async_trait]
pub trait RecentProjectListing: Send + Sync + std::fmt::Debug {
    /// Most recent first; those whose folder is gone are left out.
    async fn recent_projects(&self) -> Vec<KnownProject>;
}

/// What the init wizard asks of Engine: `Engine::inspect`, then `Engine::init_project_for`.
#[async_trait]
pub trait ProjectInitializing: Send + Sync + std::fmt::Debug {
    /// Fails when `root` isn't a folder or `xcodebuild` doesn't answer.
    async fn inspect(&self, root: &Path) -> Result<ProjectDescriptor, CrampetError>;

    /// Fails when `root` is already a project or no simulator is available.
    async fn init_project(
        &self,
        root: &Path,
        target: AppTarget,
        model: Option<&str>,
    ) -> Result<Project, CrampetError>;
}

/// The projects Welcome lists to open again.
#[derive(Debug)]
pub struct RecentProjectsModel {
    pub projects: Vec<KnownProject>,
    recents: Arc<dyn RecentProjectListing>,
}

impl RecentProjectsModel {
    pub fn new(recents: Arc<dyn RecentProjectListing>) -> Self {
        Self {
            projects: Vec::new(),
            recents,
        }
    }

    pub async fn load(&mut self) {
        self.begin_load().run(self).await;
    }

    pub fn begin_load(&mut self) -> Step<Self> {
        let recents = Arc::clone(&self.recents);
        Step::then(
            async move { recents.recent_projects().await },
            |model: &mut Self, projects| model.projects = projects,
        )
    }
}

/// `KnownProject.name`: its folder's name.
pub fn known_project_name(project: &KnownProject) -> String {
    project
        .root
        .file_name()
        .map_or_default(|n| n.to_string_lossy().into_owned())
}
