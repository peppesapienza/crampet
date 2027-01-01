use std::collections::{HashSet, VecDeque};
use std::sync::Arc;

use crampet_primitives::{CrampetError, FlowId, SessionId};
use crampet_projects::Project;
use crampet_projects::config::{AgentProgram, AgentRole, ServicesChange};

use super::{CheckoutReference, ProjectOpening, Route};
use crate::authoring::{AuthoringModel, AuthoringSessions};
use crate::device::DeviceStreaming;
use crate::evidence::{EvidenceModel, EvidenceReading};
use crate::flows::{FlowCatalog, FlowsModel};
use crate::heals::{Healing, HealsModel};
use crate::replay::{FrameTrackReading, ReplayModel};
use crate::runs::{RunLauncher, RunSetupModel};
use crate::sessions::{SessionEvents, SessionListModel, SessionListing};
use crate::settings::{AgentAccess, AgentSignInModel, ProjectConfiguring};
use crate::step::Step;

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
    + FrameTrackReading
    + AgentAccess
    + ProjectConfiguring
    + Healing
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
        + FrameTrackReading
        + AgentAccess
        + ProjectConfiguring
        + Healing
{
}

/// A change to the project's `crampet.yaml`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ConfigChange {
    /// The agent and model a role uses; `None` is the default.
    Agent(AgentRole, Option<AgentProgram>, Option<String>),
    /// The services the project's simulator goes without (D84).
    Services(ServicesChange),
}

#[derive(Debug, Clone, PartialEq)]
pub enum WindowPhase {
    Opening,
    Opened(Box<Project>),
    /// A restored window whose checkout moved or no longer reads.
    Failed(CrampetError),
}

/// A session's page shows its run, the files it wrote as evidence, or, once it has ended, its
/// replay (#136).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum SessionTab {
    #[default]
    Run,
    Evidence,
    Replay,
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
    /// The replay of the session on screen, read the first time its tab shows.
    replay: Option<ReplayModel>,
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
    /// The Heal Inbox: the project's heals, and the one open.
    pub heals: HealsModel,
    /// Serves the events of the sessions the sidebar lists.
    pub session_events: Arc<dyn SessionEvents>,
    /// Serves the live mirror of the sessions the sidebar lists.
    pub devices: Arc<dyn DeviceStreaming>,
    evidence_reader: Arc<dyn EvidenceReading>,
    frame_reader: Arc<dyn FrameTrackReading>,
    /// The Agents screen's sign-in, which is this machine's rather than the project's
    /// (ADR-0017).
    pub agents: AgentSignInModel,
    /// The program the Agents screen shows, kept like an opened flow while the window lives.
    pub agent_page: Option<AgentPage>,
    /// Why the last change to `crampet.yaml` wasn't saved; the user dismisses it.
    pub config_failure: Option<CrampetError>,
    /// Changes waiting for the save under way.
    config_saves: VecDeque<ConfigChange>,
    is_saving_config: bool,
    /// The sessions this window started: the only ones this process can stop.
    started_here: HashSet<SessionId>,
    projects: Arc<dyn ProjectOpening>,
    catalog: Arc<dyn FlowCatalog>,
    configuration: Arc<dyn ProjectConfiguring>,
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
            replay: None,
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
            heals: HealsModel::new(services.clone(), services.clone(), services.clone()),
            session_events: services.clone(),
            devices: services.clone(),
            evidence_reader: services.clone(),
            frame_reader: services.clone(),
            agents: AgentSignInModel::new(services.clone()),
            agent_page: None,
            config_failure: None,
            config_saves: VecDeque::new(),
            is_saving_config: false,
            started_here: HashSet::new(),
            projects: services.clone(),
            catalog: services.clone(),
            configuration: services,
        }
    }

    pub fn phase(&self) -> &WindowPhase {
        &self.phase
    }

    pub fn route(&self) -> Route {
        self.route
    }

    /// Shows `route`; a new session's page starts with its own evidence and replay, and other
    /// places have none.
    pub fn set_route(&mut self, route: Route) {
        self.route = route;
        let Route::Session(id) = route else {
            self.evidence = None;
            self.replay = None;
            return;
        };
        if self.evidence.as_ref().map(|e| e.session) != Some(id) {
            self.evidence = Some(EvidenceModel::new(id, Arc::clone(&self.evidence_reader)));
        }
        if self.replay.as_ref().map(|r| r.session) != Some(id) {
            self.replay = Some(ReplayModel::new(
                id,
                Arc::clone(&self.session_events),
                Arc::clone(&self.frame_reader),
                Arc::clone(&self.evidence_reader),
            ));
        }
    }

    pub fn replay(&self) -> Option<&ReplayModel> {
        self.replay.as_ref()
    }

    pub fn replay_mut(&mut self) -> Option<&mut ReplayModel> {
        self.replay.as_mut()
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
        self.begin_open().run(self).await;
    }

    pub fn begin_open(&mut self) -> Step<Self> {
        self.phase = WindowPhase::Opening;
        self.flows = None;
        let (projects, folder) = (Arc::clone(&self.projects), self.checkout.folder.clone());
        Step::wait(
            async move { projects.open_project(&folder).await },
            |model: &mut Self, opened| {
                let project = match opened {
                    Ok(project) => project,
                    Err(error) => {
                        model.phase = WindowPhase::Failed(error);
                        return Step::Done;
                    }
                };
                model.phase = WindowPhase::Opened(Box::new(project.clone()));
                model.authoring.open(project.clone());
                model.flows = Some(FlowsModel::new(project.clone(), Arc::clone(&model.catalog)));
                // For the sidebar's counts, the flows and the heals; their screens read them
                // again when they show. The four share nothing, and the simulator list behind `run_setup`
                // takes a process.
                Step::All(vec![
                    model
                        .sessions
                        .begin_open(project.clone())
                        .lens(Self::sessions),
                    model.heals.begin_open(project.clone()).lens(Self::heals),
                    model.run_setup.begin_open(project).lens(Self::run_setup),
                    model.flows_step(FlowsModel::begin_load),
                ])
            },
        )
    }

    // Lenses: `Step::lens` takes one that may find nothing, as `flows_model` can.
    #[expect(
        clippy::unnecessary_wraps,
        reason = "a lens may find nothing, as `flows_model` can"
    )]
    fn sessions(model: &mut Self) -> Option<&mut SessionListModel> {
        Some(&mut model.sessions)
    }

    #[expect(
        clippy::unnecessary_wraps,
        reason = "a lens may find nothing, as `flows_model` can"
    )]
    fn heals(model: &mut Self) -> Option<&mut HealsModel> {
        Some(&mut model.heals)
    }

    #[expect(
        clippy::unnecessary_wraps,
        reason = "a lens may find nothing, as `flows_model` can"
    )]
    fn run_setup(model: &mut Self) -> Option<&mut RunSetupModel> {
        Some(&mut model.run_setup)
    }

    fn flows_model(model: &mut Self) -> Option<&mut FlowsModel> {
        model.flows.as_mut()
    }

    /// A step of the Flows screen's model, which applies while the window keeps it.
    pub fn flows_step(
        &mut self,
        step: impl FnOnce(&mut FlowsModel) -> Step<FlowsModel>,
    ) -> Step<Self> {
        self.flows
            .as_mut()
            .map_or(Step::Done, |flows| step(flows).lens(Self::flows_model))
    }

    /// The sidebar's sessions, read again.
    pub fn begin_refresh_sessions(&mut self) -> Step<Self> {
        self.sessions.begin_refresh().lens(Self::sessions)
    }

    /// One of the Heal Inbox's intents, applied to the window's model when it answers.
    pub fn heals_step(
        &mut self,
        intent: impl FnOnce(&mut HealsModel) -> Step<HealsModel>,
    ) -> Step<Self> {
        intent(&mut self.heals).lens(Self::heals)
    }

    /// Accepts a heal's proposal, which writes flow files: the Flows screen reads them again.
    pub fn begin_accept_heal(&mut self, id: SessionId) -> Step<Self> {
        self.heals_step(|heals| heals.begin_accept(id))
            .and_then(|model: &mut Self| model.flows_step(FlowsModel::begin_load))
    }

    /// Makes `role` run on `program` with `model` (`None`: the defaults) in the project's
    /// `crampet.yaml`, and keeps the config that was written. Saves run one after another, each
    /// reading the file the last one wrote, whoever started it.
    pub async fn set_agent(
        &mut self,
        role: AgentRole,
        program: Option<AgentProgram>,
        model: Option<&str>,
    ) {
        self.begin_set_agent(role, program, model).run(self).await;
    }

    pub fn begin_set_agent(
        &mut self,
        role: AgentRole,
        program: Option<AgentProgram>,
        model: Option<&str>,
    ) -> Step<Self> {
        self.begin_change(ConfigChange::Agent(role, program, model.map(str::to_owned)))
    }

    /// Saves `change` in `crampet.yaml` after those under way, and keeps the config written.
    pub fn begin_change(&mut self, change: ConfigChange) -> Step<Self> {
        self.config_saves.push_back(change);
        if self.is_saving_config {
            // The save under way starts this one when it's done.
            return Step::Done;
        }
        self.next_config_save()
    }

    fn next_config_save(&mut self) -> Step<Self> {
        let Some(change) = self.config_saves.pop_front() else {
            self.is_saving_config = false;
            return Step::Done;
        };
        let Some(project) = self.project().cloned() else {
            self.config_saves.clear();
            self.is_saving_config = false;
            return Step::Done;
        };
        self.is_saving_config = true;
        let configuration = Arc::clone(&self.configuration);
        Step::wait(
            async move {
                match change {
                    ConfigChange::Agent(role, program, model) => {
                        configuration
                            .set_agent(role, program, model.as_deref(), &project)
                            .await
                    }
                    ConfigChange::Services(change) => {
                        configuration.set_services(&change, &project).await
                    }
                }
            },
            |window: &mut Self, saved| {
                match saved {
                    Ok(project) => window.phase = WindowPhase::Opened(Box::new(project)),
                    Err(error) => window.config_failure = Some(error),
                }
                window.next_config_save()
            },
        )
    }

    pub fn retry(&mut self) {
        self.open_attempt += 1;
    }

    /// Starts a run of `flows` (every flow when there are none) and shows its session.
    pub async fn start_run(&mut self, flows: Vec<FlowId>, tags: Vec<String>) {
        self.begin_start_run(flows, tags).run(self).await;
    }

    pub fn begin_start_run(&mut self, flows: Vec<FlowId>, tags: Vec<String>) -> Step<Self> {
        // Kept for the heals: the picker may move while the run goes.
        let device = self.run_setup.device.clone();
        let Some(launch) = self.run_setup.begin_start(flows, tags) else {
            return Step::Done;
        };
        Step::wait(launch, move |model: &mut Self, launched| {
            let Some(id) = model.run_setup.finish_start(launched) else {
                return Step::Done;
            };
            model.started_here.insert(id);
            model.set_route(Route::Session(id));
            Step::All(vec![
                model.begin_refresh_sessions(),
                model.heals_step(|heals| heals.begin_after_run(id, device)),
            ])
        })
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
        self.begin_start_authoring().run(self).await;
    }

    pub fn begin_start_authoring(&mut self) -> Step<Self> {
        let device = self.run_setup.device.clone();
        self.authoring_step(|authoring| authoring.begin_start(device))
    }

    /// One of the Author screen's intents, applied to the window's session when it answers.
    pub fn authoring_step(
        &mut self,
        intent: impl FnOnce(&mut AuthoringModel) -> Step<AuthoringModel>,
    ) -> Step<Self> {
        intent(&mut self.authoring).lens(|model: &mut Self| Some(&mut model.authoring))
    }

    /// The authoring session saved its flow: the Flows screen lists it.
    pub async fn authored_flow_saved(&mut self) {
        self.begin_authored_flow_saved().run(self).await;
    }

    pub fn begin_authored_flow_saved(&mut self) -> Step<Self> {
        self.flows_step(FlowsModel::begin_load)
    }

    /// Opens the flow the authoring session saved on the Flows screen.
    pub async fn show_authored_flow(&mut self) {
        self.begin_show_authored_flow().run(self).await;
    }

    pub fn begin_show_authored_flow(&mut self) -> Step<Self> {
        let Some(saved) = self.authoring.state().saved.clone() else {
            return Step::Done;
        };
        if self.flows.is_none() {
            return Step::Done;
        }
        self.flows_step(FlowsModel::begin_load)
            .and_then(move |model: &mut Self| {
                if let Some(flows) = &mut model.flows {
                    flows.opened_flow = Some(saved.flow_id);
                    model.set_route(Route::Flows);
                }
                Step::Done
            })
    }

    /// Whether the session on screen is one this window started, which `cancel_run` can stop:
    /// one of its runs, or the Author screen's session.
    pub fn can_cancel(&self) -> bool {
        match self.route {
            Route::Session(id) => self.started_here.contains(&id),
            Route::Author => self.authoring.can_cancel(),
            Route::HealInbox => self.working_heal_started_here().is_some(),
            _ => false,
        }
    }

    /// The open heal, while it works and this window can stop it.
    fn working_heal_started_here(&self) -> Option<SessionId> {
        let page = self.heals.page()?;
        (self.heals.started_here(&page.id) && !page.state.is_over()).then_some(page.id)
    }

    /// Stops the session on screen, if this window started it.
    pub async fn cancel_run(&mut self) {
        self.begin_cancel_run().run(self).await;
    }

    pub fn begin_cancel_run(&mut self) -> Step<Self> {
        match self.route {
            Route::Session(id) if self.started_here.contains(&id) => {
                Step::wait(self.run_setup.cancelling(id), |model: &mut Self, ()| {
                    model.begin_refresh_sessions()
                })
            }
            Route::Author => self.authoring.cancelling().map_or(Step::Done, |cancel| {
                Step::then(cancel, |_: &mut Self, ()| {})
            }),
            Route::HealInbox => self.working_heal_started_here().map_or(Step::Done, |id| {
                Step::then(self.run_setup.cancelling(id), |_: &mut Self, ()| {})
            }),
            _ => Step::Done,
        }
    }

    pub fn toggle_inspector(&mut self) {
        self.is_inspector_presented = !self.is_inspector_presented;
    }
}
