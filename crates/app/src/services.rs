//! Every port of `crampet-workspace` over `Engine`, on a type of the app's, which also moves each
//! call to the runtime. A call that only reads, or
//! waits for the user, stops when its future is dropped; one that writes runs to its end.

use std::collections::HashMap;
use std::path::{Path, PathBuf};

use async_trait::async_trait;
use crampet_device::{DeviceInfo, ScreenFrames, Snapshot};
use crampet_engine::sign_in::AgentSignIn;
use crampet_engine::{
    AuthoringReply, AuthoringRequest, Engine, HealDetail, HealRequest, HealSummary, KeepsDriver,
    LastGreenEvidence, RunRequest, SessionEvidence, SessionFrame, SessionSummary,
};

use crampet_execution::{RecordedResult, StepPath};
use crampet_flows::Flow;
use crampet_primitives::{CrampetError, FlowId, RunId, SessionId};
use crampet_projects::config::{AgentProgram, AgentRole, ServicesChange};
use crampet_projects::{AppTarget, KnownProject, Project, ProjectDescriptor};
use crampet_workspace::authoring::AuthoringSessions;
use crampet_workspace::device::{DeviceFrames, DeviceStreaming};
use crampet_workspace::evidence::EvidenceReading;
use crampet_workspace::flows::FlowCatalog;
use crampet_workspace::heals::Healing;
use crampet_workspace::replay::FrameTrackReading;
use crampet_workspace::runs::RunLauncher;
use crampet_workspace::sessions::{SessionEntries, SessionEvents, SessionListing};
use crampet_workspace::settings::{AgentAccess, ProjectConfiguring, SimulatorSetting};
use crampet_workspace::welcome::{
    DoctorChecks, Doctoring, ProjectInitializing, RecentProjectListing,
};
use crampet_workspace::window::{CheckoutReference, ProjectOpening};

use crate::bridge::{Bridge, answer, flatten};

/// The app's live services: what every window and model is given.
#[derive(Debug, Clone)]
pub struct EngineServices {
    engine: Engine,
    bridge: Bridge,
}

impl EngineServices {
    pub fn new(engine: Engine, bridge: Bridge) -> Self {
        Self { engine, bridge }
    }

    async fn read<T, F>(&self, call: impl FnOnce(Engine) -> F) -> Result<T, CrampetError>
    where
        T: Send + 'static,
        F: Future<Output = Result<T, CrampetError>> + Send + 'static,
    {
        flatten(self.bridge.cancellable(call(self.engine.clone())).await)
    }

    async fn write<T, F>(&self, call: impl FnOnce(Engine) -> F) -> Result<T, CrampetError>
    where
        T: Send + 'static,
        F: Future<Output = Result<T, CrampetError>> + Send + 'static,
    {
        flatten(self.bridge.detached(call(self.engine.clone())).await)
    }

    async fn blocking<T: Send + 'static>(
        &self,
        call: impl FnOnce(Engine) -> Result<T, CrampetError> + Send + 'static,
    ) -> Result<T, CrampetError> {
        let engine = self.engine.clone();
        flatten(self.bridge.blocking(move || call(engine)).await)
    }

    /// When a project's window closes: nothing waits for it.
    pub(crate) fn release_simulators(&self, checkout: &CheckoutReference) {
        let (engine, folder) = (self.engine.clone(), checkout.folder.clone());
        self.bridge
            .in_background(async move { engine.release_simulators(&folder) });
    }

    async fn stop_session(&self, session: &SessionId) {
        let (engine, session) = (self.engine.clone(), *session);
        answer(
            self.bridge
                .detached(async move { engine.cancel(&session).await })
                .await,
        )
        .await;
    }
}

#[async_trait]
impl SessionEvents for EngineServices {
    async fn events(&self, session: &SessionId, seq: u64) -> SessionEntries {
        let (sender, entries) = SessionEntries::channel();
        let (engine, session, forward) = (self.engine.clone(), *session, sender.clone());
        let reader = async move { sender.closed().await };
        self.bridge.while_read(reader, async move {
            let mut stream = engine.events(&session, seq).await;
            while let Some(entry) = stream.next().await {
                if forward.send(entry).is_err() {
                    break;
                }
            }
        });
        entries
    }
}

#[async_trait]
impl SessionListing for EngineServices {
    async fn sessions(
        &self,
        project: &Project,
        limit: usize,
    ) -> Result<Vec<SessionSummary>, CrampetError> {
        let project = project.clone();
        self.read(|engine| async move { engine.sessions(&project, limit).await })
            .await
    }
}

/// Whether the sessions the app starts share a driver, as the machine's settings say.
fn keeps_driver(engine: &Engine) -> KeepsDriver {
    // Settings that don't read only make the session slower.
    let is_kept = engine.keeps_simulator_ready().unwrap_or_else(|error| {
        tracing::warn!("the simulator isn't kept ready: {error:#}");
        false
    });
    if is_kept {
        KeepsDriver::InProcess
    } else {
        KeepsDriver::No
    }
}

#[async_trait]
impl Healing for EngineServices {
    async fn heals(&self, project: &Project) -> Result<Vec<HealSummary>, CrampetError> {
        let project = project.clone();
        self.read(|engine| async move { engine.heals(&project).await })
            .await
    }

    async fn heal(&self, project: &Project, id: &SessionId) -> Result<HealDetail, CrampetError> {
        let (project, id) = (project.clone(), *id);
        self.read(|engine| async move { engine.heal(&project, &id).await })
            .await
    }

    async fn accept_heal(&self, project: &Project, id: &SessionId) -> Result<(), CrampetError> {
        let (project, id) = (project.clone(), *id);
        self.write(|engine| async move { engine.accept_heal(&project, &id).await })
            .await
    }

    async fn reject_heal(&self, project: &Project, id: &SessionId) -> Result<(), CrampetError> {
        let (project, id) = (project.clone(), *id);
        self.write(|engine| async move { engine.reject_heal(&project, &id).await })
            .await
    }

    async fn promote_fallbacks(&self, project: &Project, run: &RunId) {
        let (project, run) = (project.clone(), *run);
        let promoted = self
            .write(|engine| async move { engine.promote_fallbacks(&project, &run).await })
            .await;
        if let Err(error) = promoted {
            tracing::warn!(%run, "the run's fallbacks weren't proposed: {error:#}");
        }
    }

    async fn heal_requests(
        &self,
        project: &Project,
        run: &RunId,
    ) -> Result<Vec<HealRequest>, CrampetError> {
        let (project, run) = (project.clone(), *run);
        self.read(|engine| async move { engine.automatic_heal_requests(&project, &run).await })
            .await
    }

    async fn start_heal(
        &self,
        project: &Project,
        mut request: HealRequest,
    ) -> Result<SessionId, CrampetError> {
        let project = project.clone();
        self.write(|engine| async move {
            request.keeps_driver = keeps_driver(&engine);
            Ok(engine.start_heal(&project, request).await?.session)
        })
        .await
    }
}

#[async_trait]
impl RunLauncher for EngineServices {
    async fn launch(
        &self,
        project: &Project,
        mut request: RunRequest,
    ) -> Result<SessionId, CrampetError> {
        let project = project.clone();
        self.write(|engine| async move {
            request.keeps_driver = keeps_driver(&engine);
            let handle = engine.start_run(&project, request).await?;
            Ok(handle.session)
        })
        .await
    }

    async fn cancel(&self, session: &SessionId) {
        self.stop_session(session).await;
    }

    async fn simulators(&self) -> Result<Vec<DeviceInfo>, CrampetError> {
        self.read(|engine| async move { engine.simulators().await })
            .await
    }
}

#[async_trait]
impl FlowCatalog for EngineServices {
    async fn all_flows(&self, project: &Project) -> Result<Vec<Flow>, CrampetError> {
        let project = project.clone();
        self.read(|engine| async move { engine.all_flows(&project).await })
            .await
    }

    fn flows_folder(&self, project: &Project) -> PathBuf {
        Engine::flows_folder(project)
    }

    async fn last_results(
        &self,
        project: &Project,
    ) -> Result<HashMap<FlowId, RecordedResult>, CrampetError> {
        let project = project.clone();
        self.read(|engine| async move { engine.last_results(&project).await })
            .await
    }

    async fn check_flow(
        &self,
        yaml: &str,
        id: Option<&FlowId>,
        project: &Project,
    ) -> Result<Flow, CrampetError> {
        let (yaml, id, project) = (yaml.to_owned(), id.cloned(), project.clone());
        self.read(|engine| async move { engine.check_flow(&yaml, id.as_ref(), &project).await })
            .await
    }

    async fn save_flow(
        &self,
        yaml: &str,
        id: Option<&FlowId>,
        project: &Project,
    ) -> Result<Flow, CrampetError> {
        let (yaml, id, project) = (yaml.to_owned(), id.cloned(), project.clone());
        self.write(|engine| async move { engine.save_flow(&yaml, id.as_ref(), &project).await })
            .await
    }
}

#[async_trait]
impl EvidenceReading for EngineServices {
    async fn evidence(&self, session: &SessionId) -> Result<SessionEvidence, CrampetError> {
        let session = *session;
        self.read(|engine| async move { engine.evidence(&session).await })
            .await
    }

    async fn snapshot(&self, file: &Path) -> Result<Snapshot, CrampetError> {
        let file = file.to_owned();
        self.blocking(move |_| Engine::snapshot(&file)).await
    }

    async fn last_green_evidence(
        &self,
        flow: &FlowId,
        step: &StepPath,
        session: &SessionId,
    ) -> Result<Option<LastGreenEvidence>, CrampetError> {
        let (flow, step, session) = (flow.clone(), step.clone(), *session);
        self.read(|engine| async move { engine.last_green_evidence(&flow, &step, &session).await })
            .await
    }
}

#[async_trait]
impl FrameTrackReading for EngineServices {
    async fn frame_track(&self, session: &SessionId) -> Result<Vec<SessionFrame>, CrampetError> {
        let session = *session;
        self.read(|engine| async move { engine.frame_track(&session).await })
            .await
    }
}

#[async_trait]
impl AuthoringSessions for EngineServices {
    async fn start_authoring_session(
        &self,
        project: &Project,
        request: AuthoringRequest,
    ) -> Result<SessionId, CrampetError> {
        let project = project.clone();
        self.write(|engine| async move {
            let handle = engine.start_authoring(&project, request).await?;
            Ok(handle.session)
        })
        .await
    }

    async fn reply(&self, session: &SessionId, reply: AuthoringReply) -> Result<(), CrampetError> {
        let session = *session;
        self.write(|engine| async move { engine.reply(&session, reply).await })
            .await
    }

    async fn cancel(&self, session: &SessionId) {
        self.stop_session(session).await;
    }
}

#[async_trait]
impl AgentAccess for EngineServices {
    async fn agent_sign_in(
        &self,
        previous: Option<&AgentSignIn>,
        refreshing_shell: bool,
    ) -> AgentSignIn {
        let (engine, previous) = (self.engine.clone(), previous.cloned());
        answer(
            self.bridge
                .cancellable(async move {
                    engine
                        .agent_sign_in(previous.as_ref(), refreshing_shell)
                        .await
                })
                .await,
        )
        .await
    }

    async fn save_api_key(&self, key: &str) -> Result<(), CrampetError> {
        let key = key.to_owned();
        self.blocking(move |engine| engine.save_api_key(&key)).await
    }

    async fn remove_api_key(&self) -> Result<(), CrampetError> {
        self.blocking(|engine| engine.remove_api_key()).await
    }

    async fn set_claude_path(&self, path: Option<&Path>) -> Result<(), CrampetError> {
        let path = path.map(Path::to_owned);
        self.blocking(move |engine| engine.set_claude_path(path.as_deref()))
            .await
    }

    async fn set_claude_config_directory(
        &self,
        directory: Option<&Path>,
    ) -> Result<(), CrampetError> {
        let directory = directory.map(Path::to_owned);
        self.blocking(move |engine| engine.set_claude_config_directory(directory.as_deref()))
            .await
    }

    fn isolated_claude_config_directory(&self) -> Option<PathBuf> {
        self.engine.isolated_claude_config_directory()
    }

    async fn set_agent_variable(
        &self,
        name: &str,
        value: &str,
        is_secret: bool,
    ) -> Result<(), CrampetError> {
        let (name, value) = (name.to_owned(), value.to_owned());
        self.blocking(move |engine| engine.set_agent_variable(&name, &value, is_secret))
            .await
    }

    async fn remove_agent_variable(&self, name: &str) -> Result<(), CrampetError> {
        let name = name.to_owned();
        self.blocking(move |engine| engine.remove_agent_variable(&name))
            .await
    }

    async fn claude_login_command(&self) -> Result<String, CrampetError> {
        self.blocking(|engine| engine.claude_login_command()).await
    }

    // The user finishes this one in the browser, and may give up: dropping it stops `claude`.
    async fn sign_in_with_claude(&self) -> Result<(), CrampetError> {
        self.read(|engine| async move { engine.sign_in_with_claude().await })
            .await
    }

    async fn sign_out_of_claude(&self) -> Result<(), CrampetError> {
        self.write(|engine| async move { engine.sign_out_of_claude().await })
            .await
    }

    async fn test_agent_sign_in(&self) -> Result<(), CrampetError> {
        self.read(|engine| async move { engine.test_agent_sign_in().await })
            .await
    }
}

#[async_trait]
impl SimulatorSetting for EngineServices {
    async fn keeps_simulator_ready(&self) -> Result<bool, CrampetError> {
        self.blocking(|engine| engine.keeps_simulator_ready()).await
    }

    async fn set_keeps_simulator_ready(&self, keeps: bool) -> Result<(), CrampetError> {
        self.blocking(move |engine| engine.set_keeps_simulator_ready(keeps))
            .await
    }
}

#[async_trait]
impl ProjectConfiguring for EngineServices {
    async fn set_agent(
        &self,
        role: AgentRole,
        program: Option<AgentProgram>,
        model: Option<&str>,
        project: &Project,
    ) -> Result<Project, CrampetError> {
        let (model, project) = (model.map(str::to_owned), project.clone());
        self.blocking(move |_| Engine::set_agent(role, program, model.as_deref(), &project))
            .await
    }

    async fn set_services(
        &self,
        change: &ServicesChange,
        project: &Project,
    ) -> Result<Project, CrampetError> {
        let (change, project) = (change.clone(), project.clone());
        self.blocking(move |_| Engine::set_services(&change, &project))
            .await
    }
}

#[async_trait]
impl DeviceStreaming for EngineServices {
    async fn frames(&self, session: &SessionId, scale: f64) -> Result<DeviceFrames, CrampetError> {
        let frames = self
            .engine
            .screen_frames(session, ScreenFrames::DEFAULT_RATE, scale)?;
        let (sender, stream) = DeviceFrames::channel();
        let forward = sender.clone();
        let reader = async move { sender.closed().await };
        self.bridge.while_read(reader, async move {
            // Starting polls the device on the current runtime, so it happens in the task.
            let mut frames = frames.start();
            while let Some(frame) = frames.next().await {
                if forward.send(frame).is_err() {
                    break;
                }
            }
        });
        Ok(stream)
    }
}

impl Doctoring for EngineServices {
    fn doctor(&self) -> DoctorChecks {
        let (sender, checks) = DoctorChecks::channel();
        let (engine, forward) = (self.engine.clone(), sender.clone());
        let reader = async move { sender.closed().await };
        self.bridge.while_read(reader, async move {
            let mut run = engine.doctor();
            while let Some(check) = run.next().await {
                if forward.send(check).is_err() {
                    break;
                }
            }
        });
        checks
    }
}

#[async_trait]
impl RecentProjectListing for EngineServices {
    async fn recent_projects(&self) -> Vec<KnownProject> {
        let engine = self.engine.clone();
        answer(
            self.bridge
                .cancellable(async move { engine.recent_projects().await })
                .await,
        )
        .await
    }
}

#[async_trait]
impl ProjectInitializing for EngineServices {
    async fn inspect(&self, root: &Path) -> Result<ProjectDescriptor, CrampetError> {
        let root = root.to_owned();
        self.read(|engine| async move { engine.inspect(&root).await })
            .await
    }

    async fn init_project(
        &self,
        root: &Path,
        target: AppTarget,
        model: Option<&str>,
    ) -> Result<Project, CrampetError> {
        let (root, model) = (root.to_owned(), model.map(str::to_owned));
        self.write(|engine| async move {
            engine
                .init_project_for(&root, target, model.as_deref())
                .await
        })
        .await
    }
}

#[async_trait]
impl ProjectOpening for EngineServices {
    async fn open_project(&self, folder: &Path) -> Result<Project, CrampetError> {
        let folder = folder.to_owned();
        self.read(|engine| async move { engine.open_project(&folder).await })
            .await
    }
}
