//! A checkout's window and its columns (D60), with places and
//! sessions in the sidebar, the route's screen in the detail, and context in the inspector.
//!
//! [`ProjectWindow`] holds the [`ProjectWindowModel`] and the views' own state: the session page's
//! run, the mirrors, the sheets, the pickers. Their tasks are started by
//! `ProjectWindow::sync`: each render compares what a task was started for with what's on
//! screen, and starts it again, or drops it, which stops it.

mod detail;
mod evidence;
pub(crate) mod inputs;
mod inspector;
mod mirror;
mod replay;
mod sidebar;
pub(crate) mod toolbar;

use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::sync::Arc;
use std::time::{Duration, SystemTime};

use gpui::prelude::*;
use gpui::{
    AnyElement, ClipboardItem, Context, FocusHandle, Focusable, SharedString, Task, Window,
    actions, div, px,
};

use crampet_design_system::{
    ActiveTheme, Button, ButtonKind, Space, Stroke, TextStyle, TypeStyled,
};
use crampet_engine::HealSummary;
use crampet_engine::session_event::SessionState;
use crampet_primitives::{CrampetError, FlowId, SessionId};
use crampet_projects::config::{AgentProgram, AgentRole};
use crampet_workspace::evidence::EvidenceModel;
use crampet_workspace::flows::FlowsModel;
use crampet_workspace::heals::HealsModel;
use crampet_workspace::runs::RunModel;
use crampet_workspace::step::Step;
use crampet_workspace::window::{AgentPage, ConfigChange, ProjectWindowModel, Route, SessionTab};

use crate::runtime::{self, drive};
use crate::sessions::report::ReportHost;
use crampet_design_system::sheet;

pub(crate) use evidence::evidence_image;
pub use evidence::image_size;
pub use mirror::{INSPECTOR_SCALE, Mirror};

actions!(
    crampet,
    [
        /// File ▸ New Flow (⌘N): the Author screen.
        NewFlow,
        /// View ▸ Toggle Inspector (⌥⌘I).
        ToggleInspector,
        /// Run ▸ Run (⌘R): every flow, in the toolbar's environment and on its device.
        Run,
        /// Run ▸ Cancel Session (⌘.).
        CancelSession,
        /// Esc: back from a flow or an agent's page, or out of a sheet.
        Back,
        /// Return: a sheet's or an alert's main button.
        DefaultAction,
        /// File ▸ Save Flow (⌘S): the open flow's YAML.
        SaveFlow,
        /// View ▸ Toggle Sidebar (⌃⌘S).
        ToggleSidebar,
        /// ↑ in the evidence list.
        SelectPreviousFile,
        /// ↓ in the evidence list.
        SelectNextFile,
        /// Space in the evidence list, as in Finder.
        ToggleQuickLook,
        /// ← in a replay: the event before.
        PreviousEvent,
        /// → in a replay: the event after.
        NextEvent,
        /// Space in a replay.
        TogglePlayback,
        /// J in a replay.
        PlaySlower,
        /// K in a replay.
        PausePlayback,
        /// L in a replay.
        PlayFaster,
    ]
);

/// The sidebar's width.
pub const SIDEBAR_WIDTH: f32 = 232.;
/// The inspector's.
pub const INSPECTOR_WIDTH: f32 = 280.;

/// What part of the window to draw: all of it, or one column, as the gallery shows them.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Columns {
    All,
    Sidebar,
    Detail,
    Inspector,
}

/// The session the detail shows: its run, followed from its log, and the flow chosen on its page.
pub(crate) struct SessionPage {
    pub(crate) id: SessionId,
    pub(crate) run: RunModel,
    pub(crate) chosen: Option<FlowId>,
    /// For `phaseChanged`: the lists that show the session are stale when it moves.
    pub(crate) phase: SessionState,
    pub(crate) follow: Task<()>,
}

/// The open heal's tasks, each keyed by what it was started for.
#[derive(Default)]
pub(crate) struct HealTasks {
    followed: Option<SessionId>,
    follow: Option<Task<()>>,
    /// A run more, its end or a decision changes what there is to read.
    loaded: Option<(SessionId, usize, bool, Option<HealSummary>)>,
    load: Option<Task<()>>,
}

/// How often the heals are read again: one can start, end or be decided from the CLI.
const HEALS_POLL: Duration = Duration::from_secs(2);

/// A picker the toolbar has open.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Menu {
    Environment,
    Device,
    Recording,
    /// A role's model, on the Agents screen.
    Model(AgentRole),
    /// The Author start form's environment.
    AuthorEnvironment,
}

/// The New Run sheet: the flows the user dropped, so every flow is chosen to begin with.
#[derive(Debug, Default)]
pub(crate) struct NewRun {
    pub(crate) dropped: HashSet<FlowId>,
}

/// A checkout's window (D60).
#[expect(clippy::struct_excessive_bools, reason = "the views' own state")]
pub struct ProjectWindow {
    pub model: ProjectWindowModel,
    pub(crate) columns: Columns,
    pub(crate) focus: FocusHandle,
    /// The evidence list's, where the arrows and Space act on files.
    pub(crate) evidence_focus: FocusHandle,
    /// The replay's, where the arrows, Space and J/K/L act on the playhead.
    pub(crate) replay_focus: FocusHandle,
    pub(crate) replay_task: Task<()>,
    /// The session `replay_task` reads: another one's starts afresh.
    pub(crate) replay_key: Option<SessionId>,
    /// The replay's pictures as images, each made once from its JPEG.
    pub(crate) replay_images: HashMap<PathBuf, Arc<gpui::Image>>,
    /// Focus the replay when it next draws: its keys work from the moment it shows.
    pub(crate) replay_focus_pending: bool,
    /// Moves the playhead while the replay plays.
    pub(crate) replay_clock: Option<Task<()>>,
    pub(crate) is_sidebar_hidden: bool,
    /// Runs each step to its end before the frame draws: the gallery's previews, which show a
    /// model as it is once loaded.
    pub(crate) preloading: bool,
    pub(crate) opened: Option<u64>,
    pub(crate) open_task: Task<()>,
    pub(crate) agents_refreshed: bool,
    pub(crate) agents_task: Task<()>,
    /// The Heal Inbox reads the heals each time it shows.
    pub(crate) heals_shown: bool,
    /// Follows and reads the heal on screen.
    pub(crate) heal_tasks: HealTasks,
    /// Reads the heals again while one works or the inbox shows.
    pub(crate) heals_poll: Option<Task<()>>,
    /// The Flows screen reads the flows each time it shows.
    pub(crate) flows_shown: bool,
    pub(crate) flows_task: Task<()>,
    pub(crate) session: Option<SessionPage>,
    pub(crate) evidence_key: Option<(SessionId, usize, usize, bool)>,
    pub(crate) evidence_task: Task<()>,
    pub(crate) preview_key: Option<(SessionId, Option<String>)>,
    pub(crate) preview_task: Task<()>,
    pub(crate) mirror: Option<Mirror>,
    pub(crate) focus_mirror: Option<Mirror>,
    pub(crate) is_focus_presented: bool,
    pub(crate) menu: Option<Menu>,
    pub(crate) new_run: Option<NewRun>,
    pub(crate) runs_page: usize,
    pub(crate) flow_tab: usize,
    /// The Claude Code page's tab: Sign In or Variables.
    pub(crate) agent_tab: usize,
    /// The roles whose model the user is typing an id for.
    pub(crate) pinning: HashSet<AgentRole>,
    /// What the Agents screen showed at the last render, to see it come and go.
    #[expect(
        clippy::option_option,
        reason = "off the screen, or on its list or a page"
    )]
    pub(crate) agents_shown: Option<Option<AgentPage>>,
    pub(crate) inputs: inputs::Inputs,
    pub(crate) author: crate::author::Author,
    /// The width it's drawn at when that isn't the OS window's, as in a gallery frame.
    pub frame_width: Option<f32>,
    /// The value `CopyableValue` copied last, which says "Copied" for a moment.
    pub(crate) copied: Option<SharedString>,
    pub(crate) copied_task: Task<()>,
    pub(crate) ticker_task: Task<()>,
    pub(crate) ticks_live: Option<bool>,
}

impl std::fmt::Debug for ProjectWindow {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ProjectWindow")
            .field("model", &self.model)
            .field("columns", &self.columns)
            .finish_non_exhaustive()
    }
}

impl ProjectWindow {
    pub fn new(model: ProjectWindowModel, cx: &mut Context<Self>) -> Self {
        Self {
            model,
            columns: Columns::All,
            focus: cx.focus_handle(),
            evidence_focus: cx.focus_handle(),
            replay_focus: cx.focus_handle(),
            replay_task: Task::ready(()),
            replay_key: None,
            replay_images: HashMap::new(),
            replay_focus_pending: false,
            replay_clock: None,
            is_sidebar_hidden: false,
            preloading: false,
            opened: None,
            open_task: Task::ready(()),
            agents_refreshed: false,
            agents_task: Task::ready(()),
            heals_shown: false,
            heal_tasks: HealTasks::default(),
            heals_poll: None,
            flows_shown: false,
            flows_task: Task::ready(()),
            session: None,
            evidence_key: None,
            evidence_task: Task::ready(()),
            preview_key: None,
            preview_task: Task::ready(()),
            mirror: None,
            focus_mirror: None,
            is_focus_presented: false,
            menu: None,
            new_run: None,
            runs_page: 0,
            flow_tab: 0,
            agent_tab: 0,
            pinning: HashSet::new(),
            agents_shown: None,
            inputs: inputs::Inputs::default(),
            author: crate::author::Author::default(),
            frame_width: None,
            copied: None,
            copied_task: Task::ready(()),
            ticker_task: Task::ready(()),
            ticks_live: None,
        }
    }

    /// The window as it is once every read it starts has answered, for the gallery: its model's
    /// steps run to their end here rather than on the runtime.
    pub fn preloaded(model: ProjectWindowModel, columns: Columns, cx: &mut Context<Self>) -> Self {
        let mut window = Self::new(model, cx);
        window.columns = columns;
        window.settle(cx);
        window
    }

    /// Runs the reads the window shows to their end, after a change to what it shows.
    pub fn settle(&mut self, cx: &mut Context<Self>) {
        self.preloading = true;
        self.sync(cx);
        self.sync(cx);
        self.preloading = false;
    }

    /// Shows the device larger, as the gallery's focus page does.
    pub fn present_focus(&mut self) {
        self.is_focus_presented = true;
    }

    /// Opens the New Run sheet.
    pub fn present_new_run(&mut self) {
        self.new_run = Some(NewRun::default());
    }

    /// Runs `step` on the views' runtime, or to its end here while preloading.
    pub(crate) fn run(&mut self, step: Step<Self>, cx: &mut Context<Self>) -> Task<()> {
        if self.preloading {
            runtime::block_on(step, self, cx);
            Task::ready(())
        } else {
            drive(step, cx)
        }
    }

    /// A step of the window's model, applied while the window lives.
    pub(crate) fn window_step(step: Step<ProjectWindowModel>) -> Step<Self> {
        step.lens(|window: &mut Self| Some(&mut window.model))
    }

    /// An intent a button or a menu sends: it goes on after the call returns.
    pub(crate) fn perform(
        &mut self,
        intent: impl FnOnce(&mut ProjectWindowModel) -> Step<ProjectWindowModel>,
        cx: &mut Context<Self>,
    ) {
        let step = Self::window_step(intent(&mut self.model));
        self.run(step, cx).detach();
        cx.notify();
    }

    /// Restarts each task whose reason changed, and drops each whose view left.
    fn sync(&mut self, cx: &mut Context<Self>) {
        // Opens the checkout, again on each retry.
        if self.opened != Some(self.model.open_attempt()) {
            self.opened = Some(self.model.open_attempt());
            let step = Self::window_step(self.model.begin_open());
            self.open_task = self.run(step, cx);
        }
        // The sidebar shows the sign-in, so it's read once if nothing has.
        if !self.agents_refreshed {
            self.agents_refreshed = true;
            if self.model.agents.state().is_none() {
                let step = self.model.agents.begin_refresh(false, false);
                let step = step.lens(|window: &mut Self| Some(&mut window.model.agents));
                self.agents_task = self.run(step, cx);
            }
        }
        self.sync_agents(cx);
        self.sync_author(cx);
        self.sync_flows(cx);
        self.sync_heals(cx);
        self.sync_session(cx);
        self.sync_evidence(cx);
        self.sync_replay(cx);
        self.sync_mirrors(cx);
        self.sync_ticker(cx);
    }

    /// Refreshes the agents each time their list shows, and on Claude Code's page when nothing's
    /// read yet; leaving that page discards its draft.
    fn sync_agents(&mut self, cx: &mut Context<Self>) {
        let shown = (self.model.route() == Route::Agents).then_some(self.model.agent_page);
        if shown == self.agents_shown {
            return;
        }
        let left = std::mem::replace(&mut self.agents_shown, shown);
        if left == Some(Some(AgentPage::ClaudeCode)) {
            self.model.agents.discard_draft();
        }
        let refreshes = match shown {
            Some(None) => true,
            Some(Some(AgentPage::ClaudeCode)) => self.model.agents.state().is_none(),
            None => false,
        };
        if refreshes {
            let step = self.model.agents.begin_refresh(false, false);
            let step = step.lens(|window: &mut Self| Some(&mut window.model.agents));
            self.agents_task = self.run(step, cx);
        }
    }

    /// A role's agent or model, saved in `crampet.yaml`.
    pub(crate) fn set_agent(
        &mut self,
        role: AgentRole,
        program: Option<AgentProgram>,
        model: Option<&str>,
        cx: &mut Context<Self>,
    ) {
        self.perform(|window| window.begin_set_agent(role, program, model), cx);
    }

    pub(crate) fn change_config(&mut self, change: ConfigChange, cx: &mut Context<Self>) {
        self.perform(|window| window.begin_change(change), cx);
    }

    /// The flows are read fresh from disk on every visit.
    fn sync_flows(&mut self, cx: &mut Context<Self>) {
        let shows = self.model.route() == Route::Flows && self.model.flows.is_some();
        if shows && !self.flows_shown {
            let step = Self::window_step(self.model.flows_step(FlowsModel::begin_load));
            self.flows_task = self.run(step, cx);
        } else if !shows && self.flows_shown {
            self.flows_task = Task::ready(());
        }
        self.flows_shown = shows;
    }

    /// The inbox's list, and the open heal's log and files. Leaving the screen stops following.
    fn sync_heals(&mut self, cx: &mut Context<Self>) {
        let shows = self.model.route() == Route::HealInbox && self.model.project().is_some();
        if shows && !self.heals_shown {
            self.perform(|model| model.heals_step(HealsModel::begin_refresh), cx);
        }
        self.heals_shown = shows;
        self.sync_heals_poll(shows || self.model.heals.is_working(), cx);
        let Some(id) = self.model.heals.page().map(|p| p.id).filter(|_| shows) else {
            self.heal_tasks = HealTasks::default();
            return;
        };
        if self.heal_tasks.followed != Some(id) {
            self.heal_tasks.followed = Some(id);
            let step = Self::window_step(self.model.heals_step(HealsModel::begin_follow));
            self.heal_tasks.follow = Some(self.run(step, cx));
        }
        let Some(page) = self.model.heals.page() else {
            return;
        };
        let summary = self.model.heals.heals.iter().find(|h| h.id == id).cloned();
        let key = (id, page.state.runs.len(), page.state.is_over(), summary);
        if self.heal_tasks.loaded.as_ref() != Some(&key) {
            self.heal_tasks.loaded = Some(key);
            let step = Self::window_step(self.model.heals_step(HealsModel::begin_load_page));
            self.heal_tasks.load = Some(self.run(step, cx));
        }
    }

    fn sync_heals_poll(&mut self, polls: bool, cx: &mut Context<Self>) {
        if !polls {
            self.heals_poll = None;
        } else if self.heals_poll.is_none() && !self.preloading {
            self.heals_poll = Some(cx.spawn(async move |window, cx| {
                loop {
                    cx.background_executor().timer(HEALS_POLL).await;
                    let refreshed = window.update(cx, |window, cx| {
                        window.perform(|model| model.heals_step(HealsModel::begin_refresh), cx);
                    });
                    if refreshed.is_err() {
                        return;
                    }
                }
            }));
        }
    }

    /// `SessionDetail`: a session the sidebar lists, followed by id from Engine; another session
    /// starts from an empty state.
    fn sync_session(&mut self, cx: &mut Context<Self>) {
        let Route::Session(id) = self.model.route() else {
            self.session = None;
            return;
        };
        if self.session.as_ref().map(|s| s.id) != Some(id) {
            let mut run = RunModel::new(std::sync::Arc::clone(&self.model.session_events));
            let follow = run
                .begin_follow(&id)
                .lens(|window: &mut Self| window.session.as_mut().map(|session| &mut session.run));
            self.session = Some(SessionPage {
                id,
                phase: run.state.phase(),
                run,
                chosen: None,
                follow: Task::ready(()),
            });
            let follow = self.run(follow, cx);
            if let Some(session) = &mut self.session {
                session.follow = follow;
            }
        }
        let Some(session) = &mut self.session else {
            return;
        };
        let phase = session.run.state.phase();
        if phase != session.phase {
            session.phase = phase;
            // `phaseChanged`: the sidebar's and the Runs page's lists are stale.
            let step = Self::window_step(self.model.begin_refresh_sessions());
            self.run(step, cx).detach();
        }
    }

    /// The Evidence tab's count and stops (`EvidenceProgress`), and its chosen file's preview.
    fn sync_evidence(&mut self, cx: &mut Context<Self>) {
        let (Some(session), Some(evidence)) = (&self.session, self.model.evidence_mut()) else {
            self.evidence_key = None;
            self.preview_key = None;
            return;
        };
        let state = &session.run.state;
        let key = (
            session.id,
            state.finished_flow_count(),
            state.flows.len(),
            state.phase().is_terminal(),
        );
        if self.evidence_key != Some(key) {
            self.evidence_key = Some(key);
            let step = evidence.begin_load(state).lens(evidence_lens);
            self.evidence_task = self.run(step, cx);
        }
        let Some(session) = &self.session else {
            return;
        };
        let shows = self.model.session_tab == SessionTab::Evidence;
        let Some(evidence) = self.model.evidence_mut() else {
            return;
        };
        let key = (session.id, evidence.selection.clone());
        if !shows {
            self.preview_key = None;
            self.preview_task = Task::ready(());
        } else if self.preview_key.as_ref() != Some(&key) {
            self.preview_key = Some(key);
            let step = evidence
                .begin_preview(&session.run.state)
                .lens(evidence_lens);
            self.preview_task = self.run(step, cx);
        }
    }

    /// The inspector's and the focus sheet's mirrors stream only while they're on screen.
    fn sync_mirrors(&mut self, cx: &mut Context<Self>) {
        let (session, is_over) = self
            .mirrored_session()
            .map_or((None, false), |(id, is_over)| (Some(id), is_over));
        let inspector = self.model.is_inspector_presented && self.columns != Columns::Sidebar;
        let target = session.filter(|_| inspector);
        let streams = !is_over && !self.is_focus_presented;
        let devices = std::sync::Arc::clone(&self.model.devices);
        let preloading = self.preloading;
        Mirror::sync(
            self,
            |window: &mut Self| &mut window.mirror,
            |window: &mut Self| window.mirror.as_mut().map(|m| &mut m.model),
            target.map(|id| (id, streams)),
            mirror::INSPECTOR_SCALE,
            &devices,
            preloading,
            cx,
        );
        let focus = session.filter(|_| self.is_focus_presented);
        Mirror::sync(
            self,
            |window: &mut Self| &mut window.focus_mirror,
            |window: &mut Self| window.focus_mirror.as_mut().map(|m| &mut m.model),
            focus.map(|id| (id, !is_over)),
            mirror::FOCUS_SCALE,
            &devices,
            preloading,
            cx,
        );
    }

    /// The session whose device the inspector mirrors, and whether it's over: the one on screen,
    /// or the Author screen's.
    pub(crate) fn mirrored_session(&self) -> Option<(SessionId, bool)> {
        match self.model.route() {
            Route::Session(id) => Some((id, self.is_session_over(id))),
            Route::Author => Some((
                *self.model.authoring.session()?,
                self.model.authoring.state().is_over(),
            )),
            _ => None,
        }
    }

    pub(crate) fn is_session_over(&self, id: SessionId) -> bool {
        self.model
            .sessions
            .sessions
            .iter()
            .find(|s| s.id == id)
            .is_some_and(|s| s.state.is_terminal())
            // Its own log says so too, for one past the sidebar's list.
            || self
                .session
                .as_ref()
                .is_some_and(|s| s.id == id && s.run.state.phase().is_terminal())
    }

    /// Clocks count by the second while a session runs, and ages by the minute.
    fn sync_ticker(&mut self, cx: &mut Context<Self>) {
        let live = self.session.as_ref().is_some_and(|s| {
            !s.run.state.phase().is_terminal() && s.run.state.started_at.is_some()
        }) || self
            .model
            .sessions
            .sessions
            .iter()
            .any(|s| !s.state.is_terminal());
        if self.ticks_live == Some(live) || self.preloading {
            return;
        }
        self.ticks_live = Some(live);
        let period = if live {
            Duration::from_secs(1)
        } else {
            Duration::from_secs(60)
        };
        self.ticker_task = cx.spawn(async move |window, cx| {
            loop {
                cx.background_executor().timer(period).await;
                if window.update(cx, |_, cx| cx.notify()).is_err() {
                    return;
                }
            }
        });
    }

    /// Copies `value` and says so for a moment.
    pub(crate) fn copy(&mut self, value: &str, cx: &mut Context<Self>) {
        cx.write_to_clipboard(ClipboardItem::new_string(value.to_owned()));
        let value = SharedString::from(value.to_owned());
        self.copied = Some(value.clone());
        self.copied_task = cx.spawn(async move |window, cx| {
            cx.background_executor()
                .timer(Duration::from_millis(1200))
                .await;
            let _ = window.update(cx, |window, cx| {
                if window.copied.as_ref() == Some(&value) {
                    window.copied = None;
                    cx.notify();
                }
            });
        });
        cx.notify();
    }

    pub(crate) fn is_copied(&self, value: &str) -> bool {
        self.copied.as_deref() == Some(value)
    }

    pub(crate) fn set_route(&mut self, route: Route, cx: &mut Context<Self>) {
        self.model.set_route(route);
        self.menu = None;
        cx.notify();
    }

    pub(crate) fn start_run(&mut self, flows: Vec<FlowId>, cx: &mut Context<Self>) {
        self.perform(|model| model.begin_start_run(flows, Vec::new()), cx);
    }

    pub(crate) fn cancel_run(&mut self, cx: &mut Context<Self>) {
        self.perform(ProjectWindowModel::begin_cancel_run, cx);
    }

    pub(crate) fn new_flow(&mut self, cx: &mut Context<Self>) {
        self.model.new_flow();
        cx.notify();
    }

    pub(crate) fn back(&mut self, cx: &mut Context<Self>) {
        if self.new_run.take().is_some()
            || std::mem::take(&mut self.is_focus_presented)
            || self.menu.take().is_some()
        {
            cx.notify();
            return;
        }
        if let Some(evidence) = self.model.evidence_mut()
            && evidence.comparison.take().is_some()
        {
            cx.notify();
            return;
        }
        match self.model.route() {
            Route::Flows => {
                if let Some(flows) = &mut self.model.flows {
                    flows.opened_flow = None;
                }
            }
            Route::Agents => self.model.agent_page = None,
            Route::HealInbox => self.model.heals.show(None),
            _ => {}
        }
        cx.notify();
    }

    /// Return: what a sheet's main button would do.
    fn default_action(&mut self, cx: &mut Context<Self>) {
        if self.dismiss_alert() {
            cx.notify();
        } else if self.new_run.is_some() {
            self.start_new_run(cx);
        } else if let Some(evidence) = self.model.evidence_mut()
            && evidence.comparison.take().is_some()
        {
            cx.notify();
        }
    }

    /// ⌘S on a flow open in the Flows screen, when its edit can be saved.
    fn save_flow(&mut self, cx: &mut Context<Self>) {
        if self.model.route() != Route::Flows {
            return;
        }
        let Some(flows) = &mut self.model.flows else {
            return;
        };
        let Some(id) = flows.opened_flow.clone() else {
            return;
        };
        if flows.editor(&id).is_some_and(|editor| editor.can_save()) {
            let step = Self::window_step(self.model.flows_step(|flows| flows.begin_save(&id)));
            self.run(step, cx).detach();
            cx.notify();
        }
    }

    /// Moves through the evidence list.
    fn select_file(&mut self, offset: isize, cx: &mut Context<Self>) {
        if let (Some(session), Some(evidence)) = (&self.session, self.model.evidence_mut()) {
            evidence.move_selection(offset, &session.run.state);
            cx.notify();
        }
    }

    fn dismiss_alert(&mut self) -> bool {
        if self.model.run_setup.start_failure.take().is_some()
            || self.model.authoring.failure.take().is_some()
            || self.model.config_failure.take().is_some()
            || self.model.heals.decision_failure.take().is_some()
        {
            return true;
        }
        self.model
            .evidence_mut()
            .is_some_and(|evidence| evidence.comparison_failure.take().is_some())
    }

    /// The failures shown in alerts: why a run didn't start, why `crampet.yaml` wasn't
    /// saved, why a comparison couldn't be made.
    fn alert(&mut self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let theme = cx.theme();
        let (title, message, dismiss): (&str, String, fn(&mut Self)) =
            if let Some(failure) = &self.model.run_setup.start_failure {
                ("Can't Start the Run", message(failure), |window| {
                    window.model.run_setup.start_failure = None;
                })
            } else if let Some(failure) = &self.model.authoring.failure {
                (
                    "Can't Do That",
                    crate::author::failure_message(failure),
                    |window| {
                        window.model.authoring.failure = None;
                    },
                )
            } else if let Some(failure) = &self.model.config_failure {
                ("Can't Save crampet.yaml", message(failure), |window| {
                    window.model.config_failure = None;
                })
            } else if let Some(failure) = &self.model.heals.decision_failure {
                ("Can't Decide on the Proposal", message(failure), |window| {
                    window.model.heals.decision_failure = None;
                })
            } else {
                let failure = self
                    .model
                    .evidence()
                    .and_then(|e| e.comparison_failure.clone())?;
                ("Can't Compare with the Last Green Run", failure, |window| {
                    if let Some(evidence) = window.model.evidence_mut() {
                        evidence.comparison_failure = None;
                    }
                })
            };
        let content = div()
            .flex()
            .flex_col()
            .gap(Space::SM)
            .w(px(320.))
            .p(Space::LG)
            .child(
                div()
                    .text_style(TextStyle::Headline)
                    .text_color(theme.ink())
                    .child(title.to_owned()),
            )
            .child(
                div()
                    .text_style(TextStyle::Callout)
                    .text_color(theme.ink_muted())
                    .child(message),
            )
            .child(
                div().flex().justify_end().pt(Space::SM).child(
                    Button::new("alert-ok", "OK")
                        .kind(ButtonKind::Primary)
                        .on_click(cx.listener(move |window, _, _, cx| {
                            dismiss(window);
                            cx.notify();
                        })),
                ),
            );
        Some(sheet("alert", content, theme))
    }
}

/// A failure's message, then its hint on the next line.
fn message(failure: &CrampetError) -> String {
    [Some(failure.message.clone()), failure.hint.clone()]
        .into_iter()
        .flatten()
        .collect::<Vec<_>>()
        .join("\n")
}

fn evidence_lens(window: &mut ProjectWindow) -> Option<&mut EvidenceModel> {
    window.model.evidence_mut()
}

impl Focusable for ProjectWindow {
    fn focus_handle(&self, _: &gpui::App) -> FocusHandle {
        self.focus.clone()
    }
}

impl ReportHost for ProjectWindow {
    fn choose_flow(&mut self, flow: FlowId, cx: &mut Context<Self>) {
        if let Some(session) = &mut self.session {
            session.chosen = Some(flow);
        }
        cx.notify();
    }

    fn cancel_session(&mut self, cx: &mut Context<Self>) {
        self.cancel_run(cx);
    }

    fn select_tab(&mut self, tab: SessionTab, cx: &mut Context<Self>) {
        self.model.session_tab = tab;
        self.replay_focus_pending = tab == SessionTab::Replay;
        cx.notify();
    }
}

impl Render for ProjectWindow {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        self.sync(cx);
        let theme = cx.theme();
        let now = SystemTime::now();
        let root = div()
            .id("project-window")
            .key_context("ProjectWindow")
            .track_focus(&self.focus)
            .relative()
            .flex()
            .size_full()
            .bg(theme.canvas())
            .text_color(theme.ink())
            .text_style(TextStyle::Body)
            .on_action(cx.listener(|window, _: &NewFlow, _, cx| window.new_flow(cx)))
            .on_action(cx.listener(|window, _: &ToggleInspector, _, cx| {
                window.model.toggle_inspector();
                cx.notify();
            }))
            .on_action(cx.listener(|window, _: &Run, _, cx| {
                if window.model.project().is_some() {
                    window.start_run(Vec::new(), cx);
                }
            }))
            .on_action(cx.listener(|window, _: &CancelSession, _, cx| {
                if window.model.can_cancel() {
                    window.cancel_run(cx);
                }
            }))
            .on_action(cx.listener(|window, _: &Back, _, cx| window.back(cx)))
            .on_action(cx.listener(|window, _: &DefaultAction, _, cx| window.default_action(cx)))
            .on_action(cx.listener(|window, _: &SaveFlow, _, cx| window.save_flow(cx)))
            .on_action(cx.listener(|window, _: &ToggleSidebar, _, cx| {
                window.is_sidebar_hidden = !window.is_sidebar_hidden;
                cx.notify();
            }))
            // The screen's main action works wherever the focus is in the window.
            .on_action(cx.listener(|window, _: &crate::author::Confirm, _, cx| {
                if window.model.route() == Route::Author {
                    window.confirm(cx);
                }
            }));
        let root = match self.columns {
            Columns::Sidebar => root.child(self.sidebar(now, cx)),
            Columns::Detail => root.child(self.detail(now, window, cx)),
            Columns::Inspector => root.child(self.inspector(cx)),
            Columns::All => {
                let pane = |width: f32| div().flex_none().w(px(width)).h_full();
                let sidebar = (!self.is_sidebar_hidden).then(|| {
                    pane(SIDEBAR_WIDTH)
                        .border_r(Stroke::HAIRLINE)
                        .border_color(theme.hairline())
                        .child(self.sidebar(now, cx))
                });
                let inspector = self.model.is_inspector_presented.then(|| {
                    pane(INSPECTOR_WIDTH)
                        .border_l(Stroke::HAIRLINE)
                        .border_color(theme.hairline())
                        .child(self.inspector(cx))
                });
                root.flex_col()
                    .child(self.title_bar(window, cx))
                    .child(
                        div()
                            .flex()
                            .flex_1()
                            .min_h_0()
                            .w_full()
                            .children(sidebar)
                            .child(
                                div()
                                    .flex_1()
                                    .min_w_0()
                                    .h_full()
                                    .child(self.detail(now, window, cx)),
                            )
                            .children(inspector),
                    )
                    .child(self.status_bar(cx))
            }
        };
        let sheets: Vec<AnyElement> = [
            self.new_run_sheet(cx),
            self.focus_sheet(cx),
            self.comparison_sheet(cx),
            self.alert(cx),
        ]
        .into_iter()
        .flatten()
        .collect();
        root.children(sheets)
    }
}
