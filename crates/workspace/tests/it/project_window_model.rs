//! A window's runs and authoring sessions, which it starts, shows and stops; and the Agents
//! screen's roles, saved through the window's model (#197).

use crate::support;

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::Mutex;
use std::time::Duration;

use async_trait::async_trait;
use crampet_device::{DeviceInfo, Snapshot};
use crampet_engine::sign_in::AgentSignIn;
use crampet_engine::{
    AuthoringReply, AuthoringRequest, HealDetail, HealRequest, HealSummary, LastGreenEvidence,
    RunRequest, SessionEvidence, SessionFrame, SessionSummary,
};

use crampet_execution::{RecordedResult, StepPath};
use crampet_flows::Flow;
use crampet_primitives::error::Code;
use crampet_primitives::{CrampetError, FlowId, RunId, SessionId, SystemService};
use crampet_projects::config::{AgentProgram, AgentRole, Services, ServicesChange};
use crampet_projects::{Project, ProjectConfig};
use crampet_workspace::authoring::AuthoringSessions;
use crampet_workspace::device::{DeviceFrames, DeviceStreaming};
use crampet_workspace::evidence::EvidenceReading;
use crampet_workspace::flows::FlowCatalog;
use crampet_workspace::heals::Healing;
use crampet_workspace::replay::FrameTrackReading;
use crampet_workspace::runs::RunLauncher;
use crampet_workspace::sessions::{SessionEntries, SessionEvents, SessionListing};
use crampet_workspace::settings::{AgentAccess, PreviewAgentAccess, ProjectConfiguring};
use crampet_workspace::step::Step;
use crampet_workspace::window::{
    CheckoutReference, ConfigChange, ProjectOpening, ProjectWindowModel, Route, SessionTab,
};

#[derive(Debug)]
struct FakeServices {
    session: SessionId,
    cancelled: Mutex<Vec<SessionId>>,
    listings: Mutex<usize>,
    launch_fails: bool,
    /// `crampet.yaml` as the last save left it.
    saved_config: Mutex<Option<ProjectConfig>>,
}

impl FakeServices {
    fn new(launch_fails: bool) -> Arc<Self> {
        Arc::new(Self {
            session: SessionId::new(),
            cancelled: Mutex::default(),
            listings: Mutex::new(0),
            launch_fails,
            saved_config: Mutex::default(),
        })
    }

    fn cancelled(&self) -> Vec<SessionId> {
        self.cancelled.lock().unwrap().clone()
    }
}

fn unused() -> CrampetError {
    CrampetError::new(Code::FlowInvalid, "unused")
}

#[async_trait]
impl ProjectOpening for FakeServices {
    async fn open_project(&self, folder: &Path) -> Result<Project, CrampetError> {
        Ok(support::project_at(
            folder.to_path_buf(),
            &["local"],
            Some("iPhone 17"),
        ))
    }
}

#[async_trait]
impl Healing for FakeServices {
    async fn heals(&self, _project: &Project) -> Result<Vec<HealSummary>, CrampetError> {
        Ok(Vec::new())
    }

    async fn heal(&self, _project: &Project, _id: &SessionId) -> Result<HealDetail, CrampetError> {
        Err(unused())
    }

    async fn accept_heal(&self, _project: &Project, _id: &SessionId) -> Result<(), CrampetError> {
        Err(unused())
    }

    async fn reject_heal(&self, _project: &Project, _id: &SessionId) -> Result<(), CrampetError> {
        Err(unused())
    }

    async fn promote_fallbacks(&self, _: &Project, _: &RunId) {}

    async fn heal_requests(
        &self,
        _project: &Project,
        _run: &RunId,
    ) -> Result<Vec<HealRequest>, CrampetError> {
        Ok(Vec::new())
    }

    async fn start_heal(
        &self,
        _project: &Project,
        _request: HealRequest,
    ) -> Result<SessionId, CrampetError> {
        Err(unused())
    }
}

#[async_trait]
impl RunLauncher for FakeServices {
    async fn launch(
        &self,
        _project: &Project,
        _request: RunRequest,
    ) -> Result<SessionId, CrampetError> {
        if self.launch_fails {
            return Err(CrampetError::new(Code::InvalidArguments, "No value for X"));
        }
        Ok(self.session)
    }

    async fn cancel(&self, session: &SessionId) {
        self.cancelled.lock().unwrap().push(*session);
    }

    async fn simulators(&self) -> Result<Vec<DeviceInfo>, CrampetError> {
        Ok(Vec::new())
    }
}

#[async_trait]
impl AuthoringSessions for FakeServices {
    async fn start_authoring_session(
        &self,
        _project: &Project,
        _request: AuthoringRequest,
    ) -> Result<SessionId, CrampetError> {
        Ok(self.session)
    }

    async fn reply(
        &self,
        _session: &SessionId,
        _reply: AuthoringReply,
    ) -> Result<(), CrampetError> {
        Ok(())
    }

    async fn cancel(&self, session: &SessionId) {
        self.cancelled.lock().unwrap().push(*session);
    }
}

#[async_trait]
impl SessionListing for FakeServices {
    async fn sessions(
        &self,
        _project: &Project,
        _limit: usize,
    ) -> Result<Vec<SessionSummary>, CrampetError> {
        *self.listings.lock().unwrap() += 1;
        Ok(Vec::new())
    }
}

#[async_trait]
impl SessionEvents for FakeServices {
    async fn events(&self, _session: &SessionId, _seq: u64) -> SessionEntries {
        SessionEntries::of([])
    }
}

#[async_trait]
impl FlowCatalog for FakeServices {
    async fn all_flows(&self, _project: &Project) -> Result<Vec<Flow>, CrampetError> {
        Ok(Vec::new())
    }

    fn flows_folder(&self, project: &Project) -> PathBuf {
        project.root.clone()
    }

    async fn last_results(
        &self,
        _project: &Project,
    ) -> Result<HashMap<FlowId, RecordedResult>, CrampetError> {
        Ok(HashMap::new())
    }

    async fn check_flow(
        &self,
        _yaml: &str,
        _id: Option<&FlowId>,
        _project: &Project,
    ) -> Result<Flow, CrampetError> {
        Err(unused())
    }

    async fn save_flow(
        &self,
        _yaml: &str,
        _id: Option<&FlowId>,
        _project: &Project,
    ) -> Result<Flow, CrampetError> {
        Err(unused())
    }
}

#[async_trait]
impl EvidenceReading for FakeServices {
    async fn evidence(&self, _session: &SessionId) -> Result<SessionEvidence, CrampetError> {
        Ok(SessionEvidence { files: Vec::new() })
    }

    async fn snapshot(&self, _file: &Path) -> Result<Snapshot, CrampetError> {
        Err(CrampetError::new(Code::StorageFailed, "unused"))
    }

    async fn last_green_evidence(
        &self,
        _flow: &FlowId,
        _step: &StepPath,
        _session: &SessionId,
    ) -> Result<Option<LastGreenEvidence>, CrampetError> {
        Ok(None)
    }
}

#[async_trait]
impl FrameTrackReading for FakeServices {
    async fn frame_track(&self, _session: &SessionId) -> Result<Vec<SessionFrame>, CrampetError> {
        Ok(Vec::new())
    }
}

#[async_trait]
impl DeviceStreaming for FakeServices {
    async fn frames(
        &self,
        _session: &SessionId,
        _scale: f64,
    ) -> Result<DeviceFrames, CrampetError> {
        Ok(DeviceFrames::channel().1)
    }
}

#[async_trait]
impl ProjectConfiguring for FakeServices {
    /// Reads the file, takes a while, then writes it, as Engine's does.
    async fn set_agent(
        &self,
        role: AgentRole,
        program: Option<AgentProgram>,
        model: Option<&str>,
        project: &Project,
    ) -> Result<Project, CrampetError> {
        let current = self
            .saved_config
            .lock()
            .unwrap()
            .clone()
            .unwrap_or_else(|| project.config.clone());
        tokio::time::sleep(Duration::from_millis(20)).await;
        let config = current.replacing(current.agents().setting(
            role,
            program,
            model.map(str::to_owned),
        ));
        *self.saved_config.lock().unwrap() = Some(config.clone());
        Ok(Project::new(project.root.clone(), config))
    }

    async fn set_services(
        &self,
        change: &ServicesChange,
        project: &Project,
    ) -> Result<Project, CrampetError> {
        tokio::time::sleep(Duration::from_millis(20)).await;
        let config = project.config.with_services(change)?;
        *self.saved_config.lock().unwrap() = Some(config.clone());
        Ok(Project::new(project.root.clone(), config))
    }
}

// Sign-in: the preview's, unused here.
#[async_trait]
impl AgentAccess for FakeServices {
    async fn agent_sign_in(
        &self,
        previous: Option<&AgentSignIn>,
        refreshing_shell: bool,
    ) -> AgentSignIn {
        PreviewAgentAccess
            .agent_sign_in(previous, refreshing_shell)
            .await
    }
    async fn save_api_key(&self, _key: &str) -> Result<(), CrampetError> {
        Ok(())
    }
    async fn remove_api_key(&self) -> Result<(), CrampetError> {
        Ok(())
    }
    async fn set_claude_path(&self, _path: Option<&Path>) -> Result<(), CrampetError> {
        Ok(())
    }
    async fn set_claude_config_directory(
        &self,
        _directory: Option<&Path>,
    ) -> Result<(), CrampetError> {
        Ok(())
    }
    fn isolated_claude_config_directory(&self) -> Option<PathBuf> {
        Some(PathBuf::from("/tmp/agents"))
    }
    async fn set_agent_variable(
        &self,
        _name: &str,
        _value: &str,
        _is_secret: bool,
    ) -> Result<(), CrampetError> {
        Ok(())
    }
    async fn remove_agent_variable(&self, _name: &str) -> Result<(), CrampetError> {
        Ok(())
    }
    async fn claude_login_command(&self) -> Result<String, CrampetError> {
        Ok("claude auth login".to_owned())
    }
    async fn sign_in_with_claude(&self) -> Result<(), CrampetError> {
        Ok(())
    }
    async fn sign_out_of_claude(&self) -> Result<(), CrampetError> {
        Ok(())
    }
    async fn test_agent_sign_in(&self) -> Result<(), CrampetError> {
        Ok(())
    }
}

fn window(services: &Arc<FakeServices>) -> ProjectWindowModel {
    ProjectWindowModel::new(
        CheckoutReference::new(support::work_app()),
        services.clone(),
    )
}

mod project_window_model_run {
    use super::*;

    #[tokio::test]
    async fn a_started_run_is_shown_and_may_be_cancelled() {
        // Given an open window
        let services = FakeServices::new(false);
        let mut model = window(&services);
        model.open().await;

        // When a run starts
        model.start_run(Vec::new(), Vec::new()).await;

        // Then its page shows and the list is read again
        assert_eq!(model.route(), Route::Session(services.session));
        assert!(model.can_cancel());
        assert_eq!(*services.listings.lock().unwrap(), 2);

        // When it's cancelled
        model.cancel_run().await;

        // Then the session is told
        assert_eq!(services.cancelled(), [services.session]);
    }

    #[tokio::test]
    async fn only_the_session_on_screen_that_this_window_started_can_be_cancelled() {
        // Given a run this window started
        for (name, route) in [
            ("another's session", Route::Session(SessionId::new())),
            ("off a session page", Route::Runs),
        ] {
            let services = FakeServices::new(false);
            let mut model = window(&services);
            model.open().await;
            model.start_run(Vec::new(), Vec::new()).await;
            model.set_route(route);

            // When cancel is pressed elsewhere
            let could = model.can_cancel();
            model.cancel_run().await;

            // Then nothing is cancelled
            assert!(!could, "{name}");
            assert_eq!(services.cancelled().len(), 0, "{name}");
        }
    }

    #[tokio::test]
    async fn the_author_screens_session_may_be_cancelled() {
        // Given an open window on the Author screen
        let services = FakeServices::new(false);
        let mut model = window(&services);
        model.open().await;
        assert_eq!(model.authoring.environment.as_deref(), Some("local"));

        model.new_flow();
        assert_eq!(model.route(), Route::Author);
        assert!(!model.can_cancel());
        model.authoring.intent = "Tap Continue".to_owned();

        // When authoring starts
        model.start_authoring().await;

        // Then it can be cancelled
        assert_eq!(model.authoring.session(), Some(&services.session));
        assert!(model.can_cancel());
        model.cancel_run().await;
        assert_eq!(services.cancelled(), [services.session]);
    }

    #[tokio::test]
    async fn the_evidence_follows_the_session_on_screen() {
        // Given typed-in evidence on a session's tab
        let mut model = window(&FakeServices::new(false));
        let first = SessionId::new();
        let second = SessionId::new();

        model.set_route(Route::Session(first));
        model.evidence_mut().expect("the session's evidence").query = "login".to_owned();
        model.session_tab = SessionTab::Evidence;

        // When the same session is shown again
        model.set_route(Route::Session(first));

        // Then its evidence is kept
        assert_eq!(model.evidence().map(|e| e.query.as_str()), Some("login"));

        // When another is shown
        model.set_route(Route::Session(second));

        // Then it gets fresh evidence on the same tab
        assert_eq!(model.evidence().map(|e| e.session), Some(second));
        assert_eq!(model.evidence().map(|e| e.query.as_str()), Some(""));
        assert_eq!(model.session_tab, SessionTab::Evidence);

        // When the window leaves sessions
        model.set_route(Route::Runs);

        // Then there's none
        assert!(model.evidence().is_none());
    }

    #[tokio::test]
    async fn a_run_that_doesnt_start_stays_on_the_screen() {
        // Given a launcher that refuses
        let services = FakeServices::new(true);
        let mut model = window(&services);
        model.open().await;
        model.set_route(Route::Runs);

        // When a run starts
        model.start_run(Vec::new(), Vec::new()).await;

        // Then the screen stays and shows why
        assert_eq!(model.route(), Route::Runs);
        assert!(!model.can_cancel());
        assert!(model.run_setup.start_failure.is_some());
    }
}

mod project_window_model_agent {
    use super::*;

    fn model_of(model: &ProjectWindowModel, role: AgentRole) -> Option<String> {
        model
            .project()
            .and_then(|p| p.config.agents().get(role).model)
    }

    #[tokio::test]
    async fn quick_service_changes_all_land() {
        // Given a first change still saving
        let mut model = window(&FakeServices::new(false));
        model.open().await;
        let first = model.begin_change(ConfigChange::Services(ServicesChange::FastMode(true)));
        for service in [SystemService::Push, SystemService::Photos] {
            let waits = model.begin_change(ConfigChange::Services(ServicesChange::Set(
                vec![service],
                true,
            )));
            assert!(waits.is_done());
        }

        // When two more are made before it lands
        first.run(&mut model).await;

        // Then all three are saved
        let services = model
            .project()
            .unwrap()
            .config
            .device
            .ios
            .clone()
            .unwrap()
            .services;
        let keep = [SystemService::Push, SystemService::Photos].into();
        assert_eq!(services, Services::Fast { keep });
        assert!(model.config_failure.is_none());
    }

    #[tokio::test]
    async fn two_quick_role_changes_are_saved_one_after_the_other() {
        // Given an open window
        let mut model = window(&FakeServices::new(false));
        model.open().await;

        // When two roles' models are set before either saves
        // Both start before either is saved; the second waits for the first.
        let planner = model.begin_set_agent(AgentRole::Planner, None, Some("opus"));
        let driving = model.begin_set_agent(AgentRole::Operator, None, Some("haiku"));
        Step::All(vec![planner, driving]).run(&mut model).await;

        // Then both are saved
        assert_eq!(
            model_of(&model, AgentRole::Planner).as_deref(),
            Some("opus")
        );
        assert_eq!(
            model_of(&model, AgentRole::Operator).as_deref(),
            Some("haiku")
        );
    }
}
