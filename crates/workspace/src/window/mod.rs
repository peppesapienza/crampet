//! `Workspace/Window`: the app's windows, one per checkout (D60), and what each shows.

mod project_window;

use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use async_trait::async_trait;
use crampet_primitives::{CrampetError, SessionId};
use crampet_projects::Project;
use serde::{Deserialize, Serialize};

pub use project_window::{
    AgentPage, ConfigChange, ProjectServices, ProjectWindowModel, SessionTab, WindowPhase,
};

/// The app's color scheme setting (D57): the view layer stores it under `STORAGE_KEY` and
/// applies it to every window, where `System` follows the OS.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Appearance {
    System,
    Light,
    Dark,
}

impl Appearance {
    pub const ALL: [Appearance; 3] = [Appearance::System, Appearance::Light, Appearance::Dark];
    pub const STORAGE_KEY: &str = "appearance";
    /// Dark by default: the design is dark-first (D57).
    pub const STANDARD: Appearance = Appearance::Dark;

    pub fn as_str(self) -> &'static str {
        match self {
            Appearance::System => "system",
            Appearance::Light => "light",
            Appearance::Dark => "dark",
        }
    }
}

/// What a project window shows: the sidebar's selection, which the window restores.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Route {
    Overview,
    /// A new flow from a journey in words (#41).
    Author,
    Flows,
    Runs,
    HealInbox,
    Environments,
    /// The coding agents and each role's agent and model (#197).
    Agents,
    /// One of the sidebar's live or recent sessions.
    Session(SessionId),
}

impl Route {
    /// The sidebar's places, in order, above its settings.
    pub const PLACES: [Route; 6] = [
        Route::Overview,
        Route::Author,
        Route::Flows,
        Route::Runs,
        Route::HealInbox,
        Route::Environments,
    ];

    /// The sidebar's Settings section, above its sessions.
    pub const SETTINGS: [Route; 1] = [Route::Agents];
}

/// What a project window is keyed by: one window per checkout (D60), and a `Project` is a
/// checkout (D45). The window is restored with it.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct CheckoutReference {
    /// The checkout's root: the folder holding `.crampet/`.
    pub folder: PathBuf,
}

impl CheckoutReference {
    pub fn new(folder: impl Into<PathBuf>) -> Self {
        Self {
            folder: folder.into(),
        }
    }

    /// Keyed by the project's root, not the folder the user picked, so any folder inside one
    /// checkout focuses the same window.
    pub fn of(project: &Project) -> Self {
        Self::new(project.root.clone())
    }

    pub fn name(&self) -> String {
        self.folder
            .file_name()
            .map_or_default(|n| n.to_string_lossy().into_owned())
    }
}

/// The checkouts with a project window open, app-wide: Welcome opens when the last one closes
/// (docs/09-macos-app.md, Scenes).
#[derive(Debug, Clone, Default)]
pub struct OpenCheckouts {
    checkouts: HashSet<CheckoutReference>,
}

impl OpenCheckouts {
    pub fn opened(&mut self, checkout: CheckoutReference) {
        self.checkouts.insert(checkout);
    }

    /// Returns whether it was the last project window, so Welcome opens again.
    pub fn closed(&mut self, checkout: &CheckoutReference) -> bool {
        self.checkouts.remove(checkout);
        self.checkouts.is_empty()
    }
}

/// Opens the project a folder is in: `Engine::open_project`.
#[async_trait]
pub trait ProjectOpening: Send + Sync + std::fmt::Debug {
    /// Fails when `folder` is in no project or its `crampet.yaml` doesn't read.
    async fn open_project(&self, folder: &Path) -> Result<Project, CrampetError>;
}

/// Opens a folder the user picked as a project, so a window is only opened for a real checkout
/// and keyed by its root (D60).
#[derive(Debug)]
pub struct OpenProjectModel {
    is_opening: bool,
    /// Shown to the user, who dismisses it by setting it to `None`.
    pub failure: Option<CrampetError>,
    projects: Arc<dyn ProjectOpening>,
}

impl OpenProjectModel {
    pub fn new(projects: Arc<dyn ProjectOpening>) -> Self {
        Self {
            is_opening: false,
            failure: None,
            projects,
        }
    }

    pub fn is_opening(&self) -> bool {
        self.is_opening
    }

    /// The checkout to open a window for, or `None` with `failure` set.
    pub async fn checkout(&mut self, folder: &Path) -> Option<CheckoutReference> {
        let open = self.begin_checkout(folder);
        let opened = open.await;
        self.finish_checkout(opened)
    }

    /// `checkout`'s read, to wait on away from the model.
    pub fn begin_checkout(
        &mut self,
        folder: &Path,
    ) -> impl Future<Output = Result<Project, CrampetError>> + Send + 'static {
        self.is_opening = true;
        let (projects, folder) = (Arc::clone(&self.projects), folder.to_path_buf());
        async move { projects.open_project(&folder).await }
    }

    pub fn finish_checkout(
        &mut self,
        opened: Result<Project, CrampetError>,
    ) -> Option<CheckoutReference> {
        self.is_opening = false;
        match opened {
            Ok(project) => Some(CheckoutReference::of(&project)),
            Err(error) => {
                self.failure = Some(error);
                None
            }
        }
    }
}
