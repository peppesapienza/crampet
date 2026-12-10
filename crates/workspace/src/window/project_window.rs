//! `ProjectWindowModel.swift`.

use std::collections::HashSet;
use std::sync::Arc;

use crampet_primitives::{CrampetError, FlowId, SessionId};
use crampet_projects::Project;
use crampet_projects::config::{AgentProgram, AgentRole};

use super::{CheckoutReference, ProjectOpening, Route};
use crate::authoring::{AuthoringModel, AuthoringSessions};
use crate::device::DeviceStreaming;
use crate::evidence::{EvidenceModel, EvidenceReading};
use crate::flows::{FlowCatalog, FlowsModel};
use crate::runs::{RunLauncher, RunSetupModel};
use crate::sessions::{SessionEvents, SessionListModel, SessionListing};
use crate::settings::{AgentAccess, AgentConfiguring, AgentSignInModel};

/// What a project window needs from Engine: opening the checkout, its flows and its sessions.
/// `crampet-app`'s Engine adapter implements every port.
pub trait ProjectServices:
    ProjectOpening
    + FlowCatalog
    + SessionListing
    + SessionEvents
    + DeviceStreaming
    + RunLauncher
    + AuthoringSessions
    + EvidenceReading
    + AgentAccess
    + AgentConfiguring
{
}

impl<T> ProjectServices for T where
    T: ProjectOpening
        + FlowCatalog
        + SessionListing
        + SessionEvents
        + DeviceStreaming
        + RunLauncher
        + AuthoringSessions
        + EvidenceReading
        + AgentAccess
        + AgentConfiguring
{
}

#[derive(Debug, Clone, PartialEq)]
pub enum WindowPhase {
    Opening,
    Opened(Box<Project>),
    /// A restored window whose checkout moved or no longer reads.
    Failed(CrampetError),
}

/// A session's page shows its run, or the files it wrote as evidence.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum SessionTab {
    #[default]
    Run,
    Evidence,
}

/// An agent program's page on the Agents screen: one per program (Codex joins with #198).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum AgentPage {
    ClaudeCode,
}

/// One project window's state (D60): its checkout, the project once open, the selection and the
/// inspector. Views bind to it and send it intents.
#[derive(Debug)]
pub struct ProjectWindowModel {
    pub checkout: CheckoutReference,
    phase: WindowPhase,
    route: Route,
    /// Kept from one session to the next, as a reader comparing runs' evidence goes through
    /// them.
    pub session_tab: SessionTab,
    /// The evidence of the session on screen: the page lists it, the inspector previews it.
    evidence: Option<EvidenceModel>,
    pub is_inspector_presented: bool,
    /// The window opens the checkout in a task keyed by this, so a retry is dropped with the
    /// window like the first attempt.
    open_attempt: u64,
    /// The Flows screen's model, made when the checkout opens and kept while the window lives,
    /// so a flow's unsaved edits survive a visit to another place.
    pub flows: Option<FlowsModel>,
    pub sessions: SessionListModel,
    /// The environment and device runs use, and starting them.
    pub run_setup: RunSetupModel,
    /// The Author screen's session, kept while the window lives so it goes on behind other
    /// places.
    pub authoring: AuthoringModel,
    /// Serves the events of the sessions the sidebar lists.
    pub session_events: Arc<dyn SessionEvents>,
    /// Serves the live mirror of the sessions the sidebar lists.
    pub devices: Arc<dyn DeviceStreaming>,
    evidence_reader: Arc<dyn EvidenceReading>,
    /// The Agents screen's sign-in, which is this machine's rather than the project's
    /// (ADR-0017).
    pub agents: AgentSignInModel,
    /// The program the Agents screen shows, kept like an opened flow while the window lives.
    pub agent_page: Option<AgentPage>,
    /// Why the last change to a role's agent or model wasn't saved; the user dismisses it.
    pub agent_role_failure: Option<CrampetError>,
    /// The sessions this window started: the only ones this process can stop.
    started_here: HashSet<SessionId>,
    projects: Arc<dyn ProjectOpening>,
    catalog: Arc<dyn FlowCatalog>,
    agent_configuration: Arc<dyn AgentConfiguring>,
}

impl ProjectWindowModel {
    pub fn new<S: ProjectServices + 'static>(
        checkout: CheckoutReference,
        services: Arc<S>,
    ) -> Self {
        Self {
            checkout,
            phase: WindowPhase::Opening,
            route: Route::Overview,
            session_tab: SessionTab::Run,
            evidence: None,
            is_inspector_presented: true,
            open_attempt: 0,
            flows: None,
            sessions: SessionListModel::new(services.clone()),
            run_setup: RunSetupModel::new(services.clone()),
            authoring: AuthoringModel::new(
                services.clone(),
                services.clone(),
                Some(services.clone()),
            ),
            session_events: services.clone(),
            devices: services.clone(),
            evidence_reader: services.clone(),
            agents: AgentSignInModel::new(services.clone()),
            agent_page: None,
            agent_role_failure: None,
            started_here: HashSet::new(),
            projects: services.clone(),
            catalog: services.clone(),
            agent_configuration: services,
        }
    }

    pub fn phase(&self) -> &WindowPhase {
        &self.phase
    }

    pub fn route(&self) -> Route {
        self.route
    }

    /// Shows `route`; a new session's page starts with its own evidence, and other places have
    /// none.
    pub fn set_route(&mut self, route: Route) {
        self.route = route;
        let Route::Session(id) = route else {
            self.evidence = None;
            return;
        };
        if self.evidence.as_ref().map(|e| e.session) != Some(id) {
            self.evidence = Some(EvidenceModel::new(id, Arc::clone(&self.evidence_reader)));
        }
    }

    pub fn evidence(&self) -> Option<&EvidenceModel> {
        self.evidence.as_ref()
    }

    pub fn evidence_mut(&mut self) -> Option<&mut EvidenceModel> {
        self.evidence.as_mut()
    }

    pub fn open_attempt(&self) -> u64 {
        self.open_attempt
    }

    pub fn project(&self) -> Option<&Project> {
        match &self.phase {
            WindowPhase::Opened(project) => Some(project.as_ref()),
            _ => None,
        }
    }

    /// Opens the checkout again on every window, restored ones included: opening is cheap and
    /// reads `crampet.yaml` as it is now.
    pub async fn open(&mut self) {
        self.phase = WindowPhase::Opening;
        self.flows = None;
        let project = match self.projects.open_project(&self.checkout.folder).await {
            Ok(project) => project,
            Err(error) => {
                self.phase = WindowPhase::Failed(error);
                return;
            }
        };
        let mut flows = FlowsModel::new(project.clone(), Arc::clone(&self.catalog));
        self.phase = WindowPhase::Opened(Box::new(project.clone()));
        self.authoring.open(project.clone());
        // For the sidebar's count, the flows; the Flows screen reads them again when it shows.
        // The three share nothing, and the simulator list behind `run_setup` takes a process.
        tokio::join!(
            self.sessions.open(project.clone()),
            self.run_setup.open(project),
            flows.load(),
        );
        self.flows = Some(flows);
    }

    /// Makes `role` run on `program` with `model` (`None`: the defaults) in the project's
    /// `crampet.yaml`, and keeps the config that was written. Saves run one after another, as
    /// each needs the model, so each reads the file the last one wrote.
    pub async fn set_agent(
        &mut self,
        role: AgentRole,
        program: Option<AgentProgram>,
        model: Option<&str>,
    ) {
        let Some(project) = self.project() else {
            return;
        };
        match self
            .agent_configuration
            .set_agent(role, program, model, project)
            .await
        {
            Ok(project) => self.phase = WindowPhase::Opened(Box::new(project)),
            Err(error) => self.agent_role_failure = Some(error),
        }
    }

    pub fn retry(&mut self) {
        self.open_attempt += 1;
    }

    /// Starts a run of `flows` (every flow when there are none) and shows its session.
    pub async fn start_run(&mut self, flows: Vec<FlowId>, tags: Vec<String>) {
        let Some(id) = self.run_setup.start(flows, tags).await else {
            return;
        };
        self.started_here.insert(id);
        self.set_route(Route::Session(id));
        self.sessions.refresh().await;
    }

    /// Shows the Author screen, with a new start form once the last session has ended.
    pub fn new_flow(&mut self) {
        self.set_route(Route::Author);
        if self.authoring.state().is_over() {
            self.authoring.reset();
        }
    }

    /// Starts authoring the Author screen's intent on the toolbar's device.
    pub async fn start_authoring(&mut self) {
        let device = self.run_setup.device.clone();
        self.authoring.start(device).await;
    }

    /// The authoring session saved its flow: the Flows screen lists it.
    pub async fn authored_flow_saved(&mut self) {
        if let Some(flows) = &mut self.flows {
            flows.load().await;
        }
    }

    /// Opens the flow the authoring session saved on the Flows screen.
    pub async fn show_authored_flow(&mut self) {
        let Some(saved) = self.authoring.state().saved.clone() else {
            return;
        };
        let Some(flows) = &mut self.flows else { return };
        flows.load().await;
        flows.opened_flow = Some(saved.flow_id);
        self.set_route(Route::Flows);
    }

    /// Whether the session on screen is one this window started, which `cancel_run` can stop:
    /// one of its runs, or the Author screen's session.
    pub fn can_cancel(&self) -> bool {
        match self.route {
            Route::Session(id) => self.started_here.contains(&id),
            Route::Author => self.authoring.can_cancel(),
            _ => false,
        }
    }

    /// Stops the session on screen, if this window started it.
    pub async fn cancel_run(&mut self) {
        match self.route {
            Route::Session(id) if self.started_here.contains(&id) => {
                self.run_setup.cancel(&id).await;
                self.sessions.refresh().await;
            }
            Route::Author => self.authoring.cancel().await,
            _ => {}
        }
    }

    pub fn toggle_inspector(&mut self) {
        self.is_inspector_presented = !self.is_inspector_presented;
    }
}
