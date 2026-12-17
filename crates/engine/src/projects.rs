//! Projects and their flows (D45).
//!
//! Opening a project is cheap: it reads `crampet.yaml` and records where the project is;
//! inspecting, which asks `xcodebuild`, is a call of its own. Later calls take the `Project`
//! opening returned; the use cases that depend on the config read `crampet.yaml` again when they
//! start (`Engine::reload`). Flow files are read afresh on every call: they're the source of truth.

use std::path::Path;
use std::sync::Arc;

use async_trait::async_trait;
use crampet_device::DeviceInfo;
use crampet_device_ios::{available_hint, newest};
use crampet_flows::{Flow, FlowLibrary, FlowRepository, FlowSummary};
use crampet_persistence::{ProjectFolder, SqliteProjectRepository};
use crampet_primitives::error::Code;
use crampet_primitives::{CrampetError, FlowId, ProjectId};
use crampet_projects::config::{
    AgentProgram, AgentRole, Container, Device, IosDevice, Services, ServicesChange, Targets,
};
use crampet_projects::{
    AppTarget, KnownProject, Project, ProjectConfig, ProjectDescriptor, ProjectInspector,
    ProjectRepository, XcodeApp, XcodeProjectReader,
};
use crampet_secrets::EnvironmentFile;

use crate::Engine;

/// How many recent projects `recent_projects` returns.
const RECENT: usize = 20;

impl Engine {
    /// Opens the project `folder` is in (its root, or a folder below it): the checkout the
    /// project's other calls take. Records it in the index (best effort), which knows each
    /// project by id at the folder it was last opened in. Fails with `INVALID_ARGS` when `folder`
    /// is in no project or it has no `crampet.yaml`, `CONFIG_INVALID` when that doesn't read.
    pub async fn open_project(&self, folder: &Path) -> Result<Project, CrampetError> {
        let project = ProjectFolder::containing(folder)?.project()?;
        tracing::debug!(root = %project.root.display(), "project opened");
        self.opened(&project).await;
        Ok(project)
    }

    /// `project` with `crampet.yaml` read again from its checkout, so an edit made since it was
    /// opened is seen (D45); there's no file watcher. The use cases that depend on the config
    /// call this when they start, and a caller that shows config-derived info can call it to
    /// refresh that. Fails with `INVALID_ARGS` when the folder no longer holds `.crampet`, `CONFIG_INVALID`
    /// when the file doesn't read, which leaves `project` usable once the file is fixed.
    pub fn reload(project: &Project) -> Result<Project, CrampetError> {
        let folder = ProjectFolder::new(&project.root);
        folder.check_exists()?;
        folder.project()
    }

    /// The projects this machine has opened, the most recent 20 first, at the folder each was
    /// last opened in; those whose folder no longer holds `.crampet` are left out. Folders are
    /// checked only until there are 20, as one on an unmounted volume can take seconds to answer.
    /// Best effort like recording is: an index that can't be read is no recent projects.
    pub async fn recent_projects(&self) -> Vec<KnownProject> {
        let Ok(index) = self.index() else {
            return Vec::new();
        };
        let Ok(known) = SqliteProjectRepository::new(index).projects().await else {
            return Vec::new();
        };
        known
            .into_iter()
            .filter(|project| ProjectFolder::new(&project.root).directory().is_dir())
            .take(RECENT)
            .collect()
    }

    /// Makes `root` a project with `config`, whose id is the new project's (D36), and opens it:
    /// writes `.crampet/crampet.yaml` in canonical form, creates `.crampet/flows/`, and makes
    /// `.crampet/.gitignore` ignore `local/` and the environments' files. Fails with
    /// `INVALID_ARGS` when `root` isn't a folder or already has a `crampet.yaml`, `INTERNAL`
    /// naming a file that couldn't be written.
    pub async fn init_project_with_config(
        &self,
        root: &Path,
        config: ProjectConfig,
    ) -> Result<Project, CrampetError> {
        let folder = ProjectFolder::new(root);
        folder.create(&config)?;
        EnvironmentFile::ignore(&folder.directory())?;
        let project = Project::new(folder.root, config);
        self.opened(&project).await;
        Ok(project)
    }

    /// `crampet init`: inspects `root`, then makes it a project as `init_project_for` does, with
    /// the app `scheme` and `bundle_id` choose (`ProjectDescriptor::target`). A folder that's
    /// already a project is refused before `xcodebuild` is asked anything.
    pub async fn init_project(
        &self,
        root: &Path,
        scheme: Option<&str>,
        bundle_id: Option<&str>,
        model: Option<&str>,
    ) -> Result<Project, CrampetError> {
        ProjectFolder::new(root).check_can_create()?;
        let target = self.inspect(root).await?.target(scheme, bundle_id)?;
        self.init_project_for(root, target, model).await
    }

    /// Makes `root` a project that tests `target` (one of `inspect`'s), with a new id and the
    /// device pinned with its runtime (D49): the `model` simulator, by default the newest iPhone.
    /// Fails with `DEVICE_NOT_FOUND` when no available simulator is a `model` (or an iPhone).
    pub async fn init_project_for(
        &self,
        root: &Path,
        target: AppTarget,
        model: Option<&str>,
    ) -> Result<Project, CrampetError> {
        ProjectFolder::new(root).check_can_create()?;
        let available = self
            .adapters()
            .on(target.platform())?
            .devices
            .list()
            .await?;
        let Some(device) = newest(&available, model) else {
            let message = model.map_or_else(
                || "No iPhone simulator is available".to_owned(),
                |model| format!("No available simulator is a `{model}`"),
            );
            return Err(CrampetError::new(Code::DeviceNotFound, message)
                .with_hint(available_hint(&available)));
        };
        let AppTarget::Ios(ios) = target;
        let mut config = ProjectConfig::new(
            ProjectId::new(uuid::Uuid::new_v4().to_string().to_uppercase()),
            Targets { ios: Some(ios) },
        )?;
        config.device = Device {
            ios: Some(pinning(device)),
            ..Device::default()
        };
        self.init_project_with_config(root, config).await
    }

    /// Makes `role` run on `program` with `model` (`None`: the defaults) in the project's
    /// `crampet.yaml`, which is read afresh and written back in canonical form, its comments lost
    /// (O4). Its budget stays. Returns the project with the new config; fails as `open_project`
    /// when the file doesn't read, `INTERNAL` when it can't be written.
    pub fn set_agent(
        role: AgentRole,
        program: Option<AgentProgram>,
        model: Option<&str>,
        project: &Project,
    ) -> Result<Project, CrampetError> {
        let folder = ProjectFolder::new(&project.root);
        let current = folder.project()?.config;
        let model = model
            .map(trimming_whitespaces)
            .filter(|model| !model.is_empty())
            .map(str::to_owned);
        let config = current.replacing(current.agents().setting(role, program, model));
        folder.save(&config)?;
        Ok(Project::new(folder.root, config))
    }

    /// Changes which system services the project's simulator goes without, in `crampet.yaml`, read
    /// and written as `set_agent` does; a change that makes no difference leaves the file alone.
    /// `CONFIG_INVALID` when it pins no simulator.
    pub fn set_services(
        change: &ServicesChange,
        project: &Project,
    ) -> Result<Project, CrampetError> {
        let folder = ProjectFolder::new(&project.root);
        let current = folder.project()?.config;
        let config = current.with_services(change)?;
        if config != current {
            folder.save(&config)?;
        }
        Ok(Project::new(folder.root, config))
    }

    /// What the folder `root` holds: the kind of app, why, and for a native iOS app the apps its
    /// schemes build. Asks `xcodebuild` about each scheme, so it takes seconds; an unsupported
    /// kind is a finding, not an error. Fails with `INVALID_ARGS` when `root` isn't a folder,
    /// `TIMEOUT` when the schemes take too long, `TOOLCHAIN_MISSING` or `PROCESS_FAILED` when
    /// `xcodebuild` doesn't answer.
    pub async fn inspect(&self, root: &Path) -> Result<ProjectDescriptor, CrampetError> {
        ProjectInspector::new(Shared(Arc::clone(&self.adapters().xcode)))
            .inspect(root)
            .await
    }

    /// The project's flows, in id order, read afresh from its files. Fails with `INVALID_ARGS`
    /// when the project's folder no longer holds `.crampet`, `FLOW_INVALID` naming every problem
    /// when the flows don't read as a set.
    pub async fn flows(&self, project: &Project) -> Result<Vec<FlowSummary>, CrampetError> {
        Ok(self.library(project).await?.summaries())
    }

    /// The project's flows with their steps, in id order.
    pub async fn all_flows(&self, project: &Project) -> Result<Vec<Flow>, CrampetError> {
        Ok(self.library(project).await?.flows)
    }

    /// The project's flow `id`; `INVALID_ARGS` when no flow has it.
    pub async fn flow(&self, id: &FlowId, project: &Project) -> Result<Flow, CrampetError> {
        self.library(project)
            .await?
            .flows
            .into_iter()
            .find(|flow| &flow.id == id)
            .ok_or_else(|| {
                CrampetError::new(Code::InvalidArguments, format!("No flow has the id `{id}`"))
                    .with_hint("List the project's flows to see their ids")
            })
    }

    pub(crate) async fn library(&self, project: &Project) -> Result<FlowLibrary, CrampetError> {
        let folder = ProjectFolder::new(&project.root);
        folder.check_exists()?;
        folder.flows().library().await
    }
}

/// What `crampet init` pins for `device` (D49): its model and its OS's major version, which any
/// point release satisfies.
fn pinning(device: &DeviceInfo) -> IosDevice {
    IosDevice {
        model: device.model.clone(),
        os: device
            .os_version
            .components
            .first()
            .map(ToString::to_string),
        services: Services::default(),
    }
}

/// `trimmingCharacters(in: .whitespaces)`: spaces and tabs, not line breaks.
fn trimming_whitespaces(text: &str) -> &str {
    text.trim_matches(|c: char| {
        c.is_whitespace()
            && !matches!(
                c,
                '\n' | '\r' | '\u{0B}' | '\u{0C}' | '\u{85}' | '\u{2028}' | '\u{2029}'
            )
    })
}

/// The engine's reader, which `ProjectInspector` takes by value.
struct Shared(Arc<dyn XcodeProjectReader>);

#[async_trait]
impl XcodeProjectReader for Shared {
    async fn schemes(
        &self,
        container: &Container,
        root: &Path,
    ) -> Result<Vec<String>, CrampetError> {
        self.0.schemes(container, root).await
    }

    async fn apps(
        &self,
        scheme: &str,
        container: &Container,
        root: &Path,
    ) -> Result<Vec<XcodeApp>, CrampetError> {
        self.0.apps(scheme, container, root).await
    }
}
