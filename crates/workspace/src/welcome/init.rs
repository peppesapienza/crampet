//! `InitProjectModel.swift`.

use std::path::PathBuf;
use std::sync::Arc;

use crampet_primitives::CrampetError;
use crampet_projects::{AppTarget, Project, ProjectDescriptor};

use super::ProjectInitializing;
use crate::step::Step;
use crate::window::CheckoutReference;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum InitPhase {
    /// Asking `xcodebuild` about the folder's schemes, which takes seconds.
    Inspecting,
    Ready,
    Creating,
}

/// The init wizard for one folder: what Crampet found there, the app to test, then writing
/// `.crampet/` (as `crampet init` does).
#[derive(Debug)]
pub struct InitProjectModel {
    pub folder: PathBuf,
    phase: InitPhase,
    /// What the folder holds; `None` until inspected, and after an inspection that failed.
    descriptor: Option<ProjectDescriptor>,
    /// Why the folder can't be set up, when what it holds isn't something Crampet tests.
    unsupported: Option<CrampetError>,
    /// The last failure, of inspecting or creating, until the next attempt.
    failure: Option<CrampetError>,
    /// One of the descriptor's targets.
    pub selected_target: Option<AppTarget>,
    projects: Arc<dyn ProjectInitializing>,
}

impl InitProjectModel {
    pub fn new(folder: impl Into<PathBuf>, projects: Arc<dyn ProjectInitializing>) -> Self {
        Self {
            folder: folder.into(),
            phase: InitPhase::Inspecting,
            descriptor: None,
            unsupported: None,
            failure: None,
            selected_target: None,
            projects,
        }
    }

    pub fn phase(&self) -> InitPhase {
        self.phase
    }

    pub fn descriptor(&self) -> Option<&ProjectDescriptor> {
        self.descriptor.as_ref()
    }

    pub fn unsupported(&self) -> Option<&CrampetError> {
        self.unsupported.as_ref()
    }

    pub fn failure(&self) -> Option<&CrampetError> {
        self.failure.as_ref()
    }

    pub fn name(&self) -> String {
        self.folder
            .file_name()
            .map_or_default(|n| n.to_string_lossy().into_owned())
    }

    pub fn can_create(&self) -> bool {
        self.phase == InitPhase::Ready
            && self.unsupported.is_none()
            && self.selected_target.is_some()
    }

    pub async fn inspect(&mut self) {
        self.begin_inspect().run(self).await;
    }

    pub fn begin_inspect(&mut self) -> Step<Self> {
        self.phase = InitPhase::Inspecting;
        self.failure = None;
        let (projects, folder) = (Arc::clone(&self.projects), self.folder.clone());
        Step::then(
            async move { projects.inspect(&folder).await },
            |model: &mut Self, inspected| {
                match inspected {
                    Ok(descriptor) => {
                        model.unsupported = descriptor.check_supported().err();
                        model.selected_target = descriptor.targets.first().cloned();
                        model.descriptor = Some(descriptor);
                    }
                    Err(error) => model.failure = Some(error),
                }
                model.phase = InitPhase::Ready;
            },
        )
    }

    /// Writes `.crampet/` for the selected app. Returns the new project's checkout, or `None`
    /// with `failure` set.
    pub async fn create(&mut self) -> Option<CheckoutReference> {
        let create = self.begin_create()?;
        let created = create.await;
        self.finish_create(created)
    }

    /// `create`'s write, to wait on away from the model; `None` when nothing can be created.
    pub fn begin_create(
        &mut self,
    ) -> Option<impl Future<Output = Result<Project, CrampetError>> + Send + 'static> {
        if !self.can_create() {
            return None;
        }
        let target = self.selected_target.clone()?;
        self.phase = InitPhase::Creating;
        let (projects, folder) = (Arc::clone(&self.projects), self.folder.clone());
        Some(async move { projects.init_project(&folder, target, None).await })
    }

    pub fn finish_create(
        &mut self,
        created: Result<Project, CrampetError>,
    ) -> Option<CheckoutReference> {
        self.phase = InitPhase::Ready;
        match created {
            Ok(project) => Some(CheckoutReference::of(&project)),
            Err(error) => {
                self.failure = Some(error);
                None
            }
        }
    }
}
