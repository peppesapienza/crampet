//! The screens in the gallery (R-O6), over the recorded sessions in `fixtures/recordings` and
//! the sample app's flows: a page for each screen.
//! Each page's view is made once, loaded to its end, and kept in a global.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, SystemTime};

use async_trait::async_trait;
use gpui::prelude::*;
use gpui::{AnyElement, AnyView, App, Global, Window, div, px};

use crampet_device::{DeviceInfo, Snapshot};
use crampet_engine::doctor::{Check, Item, Status};
use crampet_engine::session_event::AuthoringState;
use crampet_engine::sign_in::AgentSignIn;
use crampet_engine::{
    AuthoringReply, AuthoringRequest, HealDetail, HealRequest, HealSummary, LastGreenEvidence,
    RunRequest, SessionEvidence, SessionFrame, SessionKind, SessionSummary, SummaryFlow,
};

use crampet_execution::{RecordedResult, StepPath};
use crampet_flows::Flow;
use crampet_primitives::error::Code;
use crampet_primitives::{
    CrampetError, FlowId, FlowSnapshotId, ProjectId, RunId, SessionId, SystemService,
};
use crampet_projects::config::{AgentProgram, AgentRole, Container, IosTarget, ServicesChange};
use crampet_projects::{
    AppTarget, KnownProject, Project, ProjectConfig, ProjectDescriptor, ProjectKind,
};
use crampet_workspace::authoring::{AuthoringModel, AuthoringSessions, PreviewAuthoring};
use crampet_workspace::device::{DeviceFrames, DeviceStreaming, FrameReplay};
use crampet_workspace::evidence::{EvidenceReading, PreviewEvidence, RecordedEvidence};
use crampet_workspace::flows::FlowCatalog;
use crampet_workspace::heals::Healing;
use crampet_workspace::replay::{FrameTrackReading, RecordedFrameTracks};
use crampet_workspace::runs::{RunLauncher, RunModel};
use crampet_workspace::sessions::{
    Pacing, SessionEntries, SessionEvents, SessionListing, SessionReplay,
};
use crampet_workspace::settings::{
    AgentAccess, PreviewAgentAccess, ProjectConfiguring, SimulatorSetting,
};
use crampet_workspace::welcome::{
    DoctorChecks, Doctoring, ProjectInitializing, RecentProjectListing,
};
use crampet_workspace::window::{
    AgentPage, Appearance, CheckoutReference, ConfigChange, ProjectOpening, ProjectWindowModel,
    Route, SessionTab,
};

use crate::heals::preview::{HealPreviews, PreviewHeal};
use crate::runtime;
use crate::sessions::recorded::RecordedSessionView;
use crate::settings::SettingsView;
use crate::welcome::{self, WelcomeView};
use crate::window::{Columns, INSPECTOR_WIDTH, Mirror, ProjectWindow, SIDEBAR_WIDTH};
use crampet_design_system::{ActiveTheme, Space};

/// A screen's page: its title and the function that draws it.
pub type Page = (&'static str, fn(&mut Window, &mut App) -> AnyElement);

/// A project window's frame in the gallery, with a detail column of `DETAIL`'s width.
const WINDOW: (f32, f32) = (SIDEBAR_WIDTH + DETAIL.0 + INSPECTOR_WIDTH, DETAIL.1);
const DETAIL: (f32, f32) = (640., 720.);

/// The sessions the gallery lists, newest first, as the index would.
const SESSIONS: [&str; 6] = [
    "failed-step",
    "frame-track",
    "orphaned-run",
    "fixture-flows",
    "cancelled-run",
    "boot-timeout",
];

pub fn pages() -> Vec<Page> {
    vec![
        ("Project window", |_, cx| window_page("project-window", cx)),
        ("Sidebar", |_, cx| window_page("sidebar", cx)),
        ("Overview", |_, cx| window_page("overview", cx)),
        ("Flows", |_, cx| window_page("flows", cx)),
        ("Flow steps", |_, cx| window_page("flow-steps", cx)),
        ("Flow YAML", |_, cx| window_page("flow-yaml", cx)),
        ("Runs", |_, cx| window_page("runs", cx)),
        ("New run", |_, cx| window_page("new-run", cx)),
        ("Session run", |_, cx| window_page("session-run", cx)),
        ("Session evidence", |_, cx| {
            window_page("session-evidence", cx)
        }),
        ("Session failed", |_, cx| window_page("session-failed", cx)),
        ("Session replay", |_, cx| window_page("session-replay", cx)),
        ("Session replay failure", |_, cx| {
            window_page("session-replay-failure", cx)
        }),
        ("Session replay frame track", |_, cx| {
            window_page("session-replay-track", cx)
        }),
        ("Session replay snapshots", |_, cx| {
            window_page("session-replay-snapshots", cx)
        }),
        ("Inspector", |_, cx| window_page("inspector", cx)),
        ("Live device", |_, cx| live_device_page(cx)),
        ("Device focus", |_, cx| window_page("device-focus", cx)),
        ("Heal inbox", |_, cx| window_page("heal", cx)),
        ("Heal inbox empty", |_, cx| window_page("heal-empty", cx)),
        ("Heal inbox, Claude Code not found", |_, cx| {
            window_page("heal-no-claude", cx)
        }),
        ("Heal proposal", |_, cx| window_page("heal-proposal", cx)),
        ("Heal proposal from a fallback", |_, cx| {
            window_page("heal-promoted", cx)
        }),
        ("Heal proposal superseded", |_, cx| {
            window_page("heal-superseded", cx)
        }),
        ("Heal needs a person", |_, cx| {
            window_page("heal-needs-human", cx)
        }),
        ("Environments", |_, cx| window_page("environments", cx)),
        ("Environments, fast mode", |_, cx| {
            window_page("environments-fast", cx)
        }),
        ("Agents", |_, cx| window_page("agents", cx)),
        ("Claude Code", |_, cx| window_page("claude-code", cx)),
        ("Claude Code variables", |_, cx| {
            window_page("claude-code-variables", cx)
        }),
        ("Author", |_, cx| window_page("author-start", cx)),
        ("Author planning", |_, cx| {
            author_page("author-planning", cx)
        }),
        ("Author plan review", |_, cx| {
            author_page("author-plan-review", cx)
        }),
        ("Author exploring", |_, cx| {
            author_page("author-exploring", cx)
        }),
        ("Author question", |_, cx| {
            author_page("author-question", cx)
        }),
        ("Author walk review", |_, cx| {
            author_page("author-walk-review", cx)
        }),
        ("Author save", |_, cx| author_page("author-save", cx)),
        ("Author saved", |_, cx| author_page("author-saved", cx)),
        ("Recorded session", |_, cx| recorded_page(cx)),
        ("Welcome", |_, cx| welcome_page(false, cx)),
        ("Set up project", |_, cx| welcome_page(true, cx)),
        ("Settings", |_, cx| settings_page(cx)),
    ]
}

/// The views the pages draw, made once.
#[derive(Default)]
struct Views(HashMap<&'static str, AnyView>);

impl Global for Views {}

fn view(key: &'static str, cx: &mut App, make: impl FnOnce(&mut App) -> AnyView) -> AnyView {
    if let Some(view) = cx.default_global::<Views>().0.get(key) {
        return view.clone();
    }
    let view = make(cx);
    cx.default_global::<Views>().0.insert(key, view.clone());
    view
}

fn framed(view: AnyView, (width, height): (f32, f32)) -> AnyElement {
    div()
        .w(px(width))
        .h(px(height))
        .flex_none()
        .overflow_hidden()
        .child(view)
        .into_any_element()
}

fn window_page(key: &'static str, cx: &mut App) -> AnyElement {
    let (columns, size) = match key {
        "sidebar" => (Columns::Sidebar, (SIDEBAR_WIDTH, WINDOW.1)),
        "inspector" => (Columns::Inspector, (INSPECTOR_WIDTH, WINDOW.1)),
        "project-window" | "new-run" | "device-focus" | "session-failed" => (Columns::All, WINDOW),
        key if key.starts_with("session-replay") => (Columns::All, REPLAY_WINDOW),
        "heal-proposal" | "heal-promoted" | "heal-superseded" | "heal-needs-human" => {
            (Columns::Detail, HEAL_PAGE)
        }
        _ => (Columns::Detail, DETAIL),
    };
    let view = view(key, cx, |cx| {
        let services = Previews::shared(cx);
        cx.new(|cx| {
            let model = ProjectWindowModel::new(
                CheckoutReference::new(services.root.clone()),
                services.clone(),
            );
            let mut window = ProjectWindow::preloaded(model, columns, cx);
            window.frame_width = Some(size.0);
            show(key, &services, &mut window, cx);
            window
        })
        .into()
    });
    framed(view, size)
}

/// Takes the window to what `key` shows, loading what it reads.
fn show(
    key: &str,
    services: &Previews,
    window: &mut ProjectWindow,
    cx: &mut gpui::Context<ProjectWindow>,
) {
    let session = |name: &str| services.session(name);
    let route = match key {
        "overview" => Route::Overview,
        "flows" | "flow-steps" | "flow-yaml" | "project-window" => Route::Flows,
        "runs" | "new-run" | "sidebar" => Route::Runs,
        key if key.starts_with("heal") => Route::HealInbox,
        "author-start" => Route::Author,
        "environments" | "environments-fast" => Route::Environments,
        "agents" | "claude-code" | "claude-code-variables" => Route::Agents,
        "session-failed" => Route::Session(session("boot-timeout")),
        "session-replay" | "session-replay-failure" => Route::Session(session("failed-step")),
        "session-replay-track" => Route::Session(session("frame-track")),
        "session-replay-snapshots" => Route::Session(services.untracked),
        _ => Route::Session(session("fixture-flows")),
    };
    window.model.set_route(route);
    let heal = match key {
        "heal-proposal" => Some(PreviewHeal::Proposed),
        "heal-superseded" => Some(PreviewHeal::Superseded),
        "heal-promoted" => Some(PreviewHeal::Promoted),
        "heal-needs-human" => Some(PreviewHeal::NeedsHuman),
        _ => None,
    };
    window
        .model
        .heals
        .show(heal.map(|heal| services.heals.id(heal)));
    if key.starts_with("claude-code") {
        window.model.agent_page = Some(AgentPage::ClaudeCode);
        window.agent_tab = usize::from(key == "claude-code-variables");
    }
    window.settle(cx);
    match key {
        "flow-steps" | "flow-yaml" => {
            if let Some(flows) = window.model.flows.as_mut() {
                flows.opened_flow = flows.rows().first().map(|row| row.id().clone());
            }
            window.flow_tab = usize::from(key == "flow-yaml");
        }
        "session-evidence" => window.model.session_tab = SessionTab::Evidence,
        key if key.starts_with("session-replay") => window.model.session_tab = SessionTab::Replay,
        "environments-fast" => {
            window.change_config(ConfigChange::Services(ServicesChange::FastMode(true)), cx);
            for service in [SystemService::Push, SystemService::Photos] {
                window.change_config(
                    ConfigChange::Services(ServicesChange::Set(vec![service], true)),
                    cx,
                );
            }
        }
        "new-run" => window.present_new_run(),
        "heal-empty" => {
            window.model.heals.heals.clear();
            // Reading the list again would fill it.
            window.heals_poll = Some(gpui::Task::ready(()));
        }
        "heal-no-claude" => {
            window.model.heals.skipped = Some(CrampetError::new(
                Code::AgentBackendUnavailable,
                "`claude` isn't on PATH or in its usual places",
            )
            .with_hint(
                "Install Claude Code (https://code.claude.com/docs) for `crampet author` and healing",
            ));
        }
        "device-focus" => window.present_focus(),
        _ => {}
    }
    window.settle(cx);
    // Each replay page stops on a step: one that passed, the one that failed, the step whose
    // start picture is older than the step before's end (§3.1), and a snapshot without a track.
    let stop = match key {
        "session-replay" => Some(("auth.sign-in-open-settings", "s3")),
        "session-replay-failure" => Some(("auth.sign-in-edit-profile", "s6")),
        "session-replay-track" => Some(("auth.sign-in-open-settings", "s5")),
        "session-replay-snapshots" => Some(("auth.sign-in-edit-profile", "s2")),
        _ => None,
    };
    if let (Some((flow, path)), Some(replay)) = (stop, window.model.replay_mut()) {
        let index = replay.timeline().events().iter().position(|event| {
            event
                .step()
                .is_some_and(|step| step.flow_id.as_str() == flow && step.path.raw_value() == path)
        });
        if let Some(index) = index {
            replay.select(index);
        }
    }
}

/// A heal's page, tall enough to show all of it.
const HEAL_PAGE: (f32, f32) = (820., 2200.);

/// The replay pages' window: a project window tall enough for the phone's screen.
const REPLAY_WINDOW: (f32, f32) = (WINDOW.0, 820.);

/// The Author screen's frame.
const AUTHOR: (f32, f32) = (820., 900.);

/// The scripted session on the fixture's welcome screen
/// (`authored-flow`), stopped at each state that waits for the person, at work, and at its end.
fn author_page(key: &'static str, cx: &mut App) -> AnyElement {
    let view = view(key, cx, |cx| {
        let phase = match key {
            "author-planning" => Some(AuthoringState::Planning),
            "author-plan-review" => Some(AuthoringState::AwaitingPlanReview),
            "author-exploring" => Some(AuthoringState::Exploring),
            "author-question" => Some(AuthoringState::NeedsInput),
            "author-walk-review" => Some(AuthoringState::AwaitingReview),
            "author-save" => Some(AuthoringState::AwaitingSave),
            _ => None,
        };
        let services = Previews::shared(cx);
        cx.new(|cx| {
            let model = ProjectWindowModel::new(
                CheckoutReference::new(services.root.clone()),
                services.clone(),
            );
            let mut window = ProjectWindow::preloaded(model, Columns::Detail, cx);
            window.frame_width = Some(AUTHOR.0);
            window.model.authoring = AuthoringModel::preview("authored-flow", phase);
            window.model.set_route(Route::Author);
            window.settle(cx);
            window
        })
        .into()
    });
    framed(view, AUTHOR)
}

/// The live mirror: the recorded frames, streaming, 260 wide on the sidebar.
struct LiveDevice {
    mirror: Option<Mirror>,
}

impl Render for LiveDevice {
    fn render(&mut self, _: &mut Window, cx: &mut gpui::Context<Self>) -> impl IntoElement {
        let theme = cx.theme();
        div().p(Space::LG).bg(theme.sidebar()).child(
            div()
                .w(px(260.))
                .children(self.mirror.as_ref().map(|m| m.view(false, px(260.)))),
        )
    }
}

fn live_device_page(cx: &mut App) -> AnyElement {
    let view = view("live-device", cx, |cx| {
        let devices: Arc<dyn DeviceStreaming> = Previews::shared(cx);
        cx.new(|cx| {
            let mut live = LiveDevice { mirror: None };
            Mirror::sync(
                &mut live,
                |live| &mut live.mirror,
                |live| live.mirror.as_mut().map(|m| &mut m.model),
                Some((SessionId::new(), true)),
                crate::window::INSPECTOR_SCALE,
                &devices,
                true,
                cx,
            );
            live
        })
        .into()
    });
    div().flex_none().child(view).into_any_element()
}

fn recorded_page(cx: &mut App) -> AnyElement {
    let view = view("recorded", cx, |cx| {
        let folder = SessionReplay::fixture_folder("fixture-flows");
        let folder = folder.canonicalize().unwrap_or(folder);
        cx.new(|cx| RecordedSessionView::replayed(&folder, SystemTime::now(), cx))
            .into()
    });
    framed(view, (DETAIL.0 + INSPECTOR_WIDTH, WINDOW.1))
}

fn welcome_page(setting_up: bool, cx: &mut App) -> AnyElement {
    let key = if setting_up { "set-up" } else { "welcome" };
    let view = view(key, cx, |cx| {
        let services = Arc::new(WelcomePreview::new());
        cx.new(|cx| {
            let mut view = WelcomeView::preloaded(services.clone(), cx);
            if setting_up {
                let step = {
                    view.set_up(services.app_folder(), cx);
                    view.initializing
                        .as_mut()
                        .map(crampet_workspace::welcome::InitProjectModel::begin_inspect)
                };
                if let (Some(step), Some(model)) = (step, view.initializing.as_mut()) {
                    runtime::block_on(step, model, cx);
                }
            }
            view
        })
        .into()
    });
    framed(view, (welcome::WIDTH, welcome::HEIGHT))
}

fn settings_page(cx: &mut App) -> AnyElement {
    let view = view("settings", cx, |cx| {
        let services = Previews::shared(cx);
        cx.new(|cx| SettingsView::new(Appearance::STANDARD, services, cx))
            .into()
    });
    div().flex_none().child(view).into_any_element()
}

/// Every port a project window asks of Engine, over the fixtures: the sample app's project and
/// flows, the recorded sessions, their frames and evidence, and agents signed in.
#[derive(Debug)]
pub struct Previews {
    root: PathBuf,
    project: Project,
    flows: Vec<Flow>,
    ids: Vec<(&'static str, SessionId)>,
    replay: SessionReplay,
    summaries: Vec<SessionSummary>,
    results: HashMap<FlowId, RecordedResult>,
    frames: FrameReplay,
    evidence: PreviewEvidence,
    /// The sessions recorded with their evidence, read from their folders.
    recorded: RecordedEvidence,
    recorded_ids: Vec<SessionId>,
    tracks: RecordedFrameTracks,
    heals: HealPreviews,
    /// `failed-step` as a session with no frame track, unlisted: the replay's snapshot fallback.
    untracked: SessionId,
}

#[derive(Default)]
struct Shared(Option<Arc<Previews>>);

impl Global for Shared {}

impl Previews {
    /// The one set the gallery's pages share, made the first time.
    pub fn shared(cx: &mut App) -> Arc<Previews> {
        if let Some(previews) = &cx.default_global::<Shared>().0 {
            return previews.clone();
        }
        let previews = Arc::new(Self::new(cx));
        cx.default_global::<Shared>().0 = Some(previews.clone());
        previews
    }

    #[expect(clippy::too_many_lines, reason = "the fixtures, read in one place")]
    fn new(cx: &App) -> Self {
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../fixtures/sample-ios-app");
        let root = root.canonicalize().unwrap_or(root);
        let crampet = root.join(".crampet");
        let yaml = std::fs::read_to_string(crampet.join("crampet.yaml")).unwrap_or_default();
        let config =
            ProjectConfig::from_yaml_text(&yaml, None).expect("the sample app's crampet.yaml");
        let project = Project::new(root.clone(), config);
        let flows = read_flows(&crampet.join("flows"));
        let ids: Vec<_> = SESSIONS
            .iter()
            .map(|name| (*name, SessionId::new()))
            .collect();
        let mut folders: HashMap<SessionId, PathBuf> = ids
            .iter()
            .map(|(name, id)| (*id, SessionReplay::fixture_folder(name)))
            .collect();
        let tracks = RecordedFrameTracks::new(folders.clone());
        let untracked = SessionId::new();
        folders.insert(untracked, SessionReplay::fixture_folder("failed-step"));
        let recorded_ids: Vec<SessionId> = ids
            .iter()
            .filter(|(name, _)| matches!(*name, "failed-step" | "frame-track"))
            .map(|(_, id)| *id)
            .chain([untracked])
            .collect();
        let recorded = RecordedEvidence::new(
            recorded_ids
                .iter()
                .map(|id| (*id, folders[id].clone()))
                .collect(),
        );
        let heals = HealPreviews::new();
        folders.extend(heals.folders());
        let replay = SessionReplay::new(folders, Pacing::Immediate);
        let mut summaries = Vec::new();
        let mut results = HashMap::new();
        let mut artifacts = Vec::new();
        for (name, id) in &ids {
            let mut run = RunModel::new(Arc::new(replay.clone()));
            let follow = run.begin_follow(id);
            runtime::block_on(follow, &mut run, cx);
            let progress = run.state.progress();
            let ended_at = progress.ended_at;
            summaries.push(SessionSummary {
                id: *id,
                kind: SessionKind::Run,
                state: run.state.phase(),
                started_at: progress.started_at.unwrap_or(SystemTime::UNIX_EPOCH),
                ended_at,
                run: progress.run.as_ref().map(|run| run.id),
                flows: progress
                    .flows
                    .iter()
                    .filter_map(|flow| {
                        let result = flow.result.as_ref()?;
                        Some(SummaryFlow {
                            id: flow.id.clone(),
                            status: result.status,
                        })
                    })
                    .collect(),
            });
            if *name == "fixture-flows" {
                artifacts.extend(progress.artifacts.iter().cloned());
                for flow in &progress.flows {
                    artifacts.extend(flow.artifacts.iter().cloned());
                    let (Some(result), Some(run)) = (&flow.result, &progress.run) else {
                        continue;
                    };
                    results.insert(
                        flow.id.clone(),
                        RecordedResult {
                            run_id: run.id,
                            flow_id: flow.id.clone(),
                            version: FlowSnapshotId(0),
                            called_versions: HashMap::new(),
                            status: result.status,
                            duration: Duration::from_millis(
                                result.duration_ms.max(0).cast_unsigned(),
                            ),
                            finished_at: ended_at.unwrap_or(SystemTime::UNIX_EPOCH),
                            stopped_at: result.stopped_at.clone(),
                            error: result.error.clone(),
                            steps: Vec::new(),
                        },
                    );
                }
            }
        }
        // The sizes a run's files have: a log, screenshots, snapshots.
        let sized: Vec<(&str, u64)> = artifacts
            .iter()
            .map(|path| {
                let bytes = if Path::new(path)
                    .extension()
                    .is_some_and(|e| e.eq_ignore_ascii_case("log"))
                {
                    48_213
                } else if Path::new(path)
                    .extension()
                    .is_some_and(|e| e.eq_ignore_ascii_case("json"))
                {
                    18_532
                } else {
                    214_877
                };
                (path.as_str(), bytes)
            })
            .collect();
        let evidence = PreviewEvidence::new(
            &SessionReplay::fixture_folder("fixture-flows"),
            &sized,
            HashMap::new(),
            None,
        );
        Self {
            root,
            project,
            flows,
            ids,
            replay,
            summaries,
            results,
            frames: FrameReplay::fixture("fixture-flows", 30., true),
            evidence,
            recorded,
            recorded_ids,
            tracks,
            heals,
            untracked,
        }
    }

    fn session(&self, name: &str) -> SessionId {
        self.ids
            .iter()
            .find(|(fixture, _)| *fixture == name)
            .map(|(_, id)| *id)
            .expect("a fixture session")
    }
}

fn read_flows(folder: &Path) -> Vec<Flow> {
    let mut files = Vec::new();
    let mut folders = vec![folder.to_path_buf()];
    while let Some(folder) = folders.pop() {
        for entry in std::fs::read_dir(&folder).into_iter().flatten().flatten() {
            let path = entry.path();
            if path.is_dir() {
                folders.push(path);
            } else if path.to_string_lossy().ends_with(".flow.yaml") {
                files.push(path);
            }
        }
    }
    files.sort();
    files
        .iter()
        .filter_map(|file| {
            let yaml = std::fs::read_to_string(file).ok()?;
            Flow::parse(&yaml, file.to_str()).ok()
        })
        .collect()
}

#[track_caller]
fn read_only() -> CrampetError {
    CrampetError::new(
        Code::InvalidArguments,
        "The gallery's previews don't change anything.",
    )
}

#[async_trait]
impl ProjectOpening for Previews {
    async fn open_project(&self, _folder: &Path) -> Result<Project, CrampetError> {
        Ok(self.project.clone())
    }
}

#[async_trait]
impl FlowCatalog for Previews {
    async fn all_flows(&self, _project: &Project) -> Result<Vec<Flow>, CrampetError> {
        Ok(self.flows.clone())
    }

    fn flows_folder(&self, project: &Project) -> PathBuf {
        project.root.join(".crampet").join("flows")
    }

    async fn last_results(
        &self,
        _project: &Project,
    ) -> Result<HashMap<FlowId, RecordedResult>, CrampetError> {
        Ok(self.results.clone())
    }

    async fn check_flow(
        &self,
        yaml: &str,
        _id: Option<&FlowId>,
        _project: &Project,
    ) -> Result<Flow, CrampetError> {
        Flow::parse(yaml, None)
    }

    async fn save_flow(
        &self,
        _yaml: &str,
        _id: Option<&FlowId>,
        _project: &Project,
    ) -> Result<Flow, CrampetError> {
        Err(read_only())
    }
}

#[async_trait]
impl SessionListing for Previews {
    async fn sessions(
        &self,
        _project: &Project,
        limit: usize,
    ) -> Result<Vec<SessionSummary>, CrampetError> {
        Ok(self.summaries.iter().take(limit).cloned().collect())
    }
}

#[async_trait]
impl SessionEvents for Previews {
    async fn events(&self, session: &SessionId, seq: u64) -> SessionEntries {
        self.replay.events(session, seq).await
    }
}

#[async_trait]
impl DeviceStreaming for Previews {
    async fn frames(&self, session: &SessionId, scale: f64) -> Result<DeviceFrames, CrampetError> {
        self.frames.frames(session, scale).await
    }
}

#[async_trait]
impl Healing for Previews {
    async fn heals(&self, _project: &Project) -> Result<Vec<HealSummary>, CrampetError> {
        Ok(self.heals.heals.clone())
    }

    async fn heal(&self, _project: &Project, id: &SessionId) -> Result<HealDetail, CrampetError> {
        self.heals.detail(id).ok_or_else(read_only)
    }

    async fn accept_heal(&self, _project: &Project, _id: &SessionId) -> Result<(), CrampetError> {
        Err(read_only())
    }

    async fn reject_heal(&self, _project: &Project, _id: &SessionId) -> Result<(), CrampetError> {
        Err(read_only())
    }

    async fn promote_fallbacks(&self, _project: &Project, _run: &RunId) {}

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
        Err(read_only())
    }
}

#[async_trait]
impl RunLauncher for Previews {
    async fn launch(
        &self,
        _project: &Project,
        _request: RunRequest,
    ) -> Result<SessionId, CrampetError> {
        Err(read_only())
    }

    async fn cancel(&self, _session: &SessionId) {}

    async fn simulators(&self) -> Result<Vec<DeviceInfo>, CrampetError> {
        Ok(Vec::new())
    }
}

#[async_trait]
impl AuthoringSessions for Previews {
    async fn start_authoring_session(
        &self,
        project: &Project,
        request: AuthoringRequest,
    ) -> Result<SessionId, CrampetError> {
        PreviewAuthoring
            .start_authoring_session(project, request)
            .await
    }

    async fn reply(&self, session: &SessionId, reply: AuthoringReply) -> Result<(), CrampetError> {
        PreviewAuthoring.reply(session, reply).await
    }

    async fn cancel(&self, session: &SessionId) {
        AuthoringSessions::cancel(&PreviewAuthoring, session).await;
    }
}

#[async_trait]
impl EvidenceReading for Previews {
    async fn evidence(&self, session: &SessionId) -> Result<SessionEvidence, CrampetError> {
        if let Some(evidence) = self.heals.evidence(session) {
            Ok(evidence)
        } else if self.recorded_ids.contains(session) {
            self.recorded.evidence(session).await
        } else {
            self.evidence.evidence(session).await
        }
    }

    async fn snapshot(&self, file: &Path) -> Result<Snapshot, CrampetError> {
        match self.evidence.snapshot(file).await {
            Ok(snapshot) => Ok(snapshot),
            Err(_) => self.recorded.snapshot(file).await,
        }
    }

    async fn last_green_evidence(
        &self,
        flow: &FlowId,
        step: &StepPath,
        session: &SessionId,
    ) -> Result<Option<LastGreenEvidence>, CrampetError> {
        self.evidence.last_green_evidence(flow, step, session).await
    }
}

#[async_trait]
impl FrameTrackReading for Previews {
    async fn frame_track(&self, session: &SessionId) -> Result<Vec<SessionFrame>, CrampetError> {
        if *session == self.untracked {
            return Ok(Vec::new());
        }
        self.tracks.frame_track(session).await
    }
}

#[async_trait]
impl SimulatorSetting for Previews {
    async fn keeps_simulator_ready(&self) -> Result<bool, CrampetError> {
        Ok(true)
    }

    async fn set_keeps_simulator_ready(&self, _keeps: bool) -> Result<(), CrampetError> {
        Ok(())
    }
}

#[async_trait]
impl AgentAccess for Previews {
    async fn agent_sign_in(
        &self,
        previous: Option<&AgentSignIn>,
        refreshing_shell: bool,
    ) -> AgentSignIn {
        PreviewAgentAccess
            .agent_sign_in(previous, refreshing_shell)
            .await
    }
    async fn save_api_key(&self, key: &str) -> Result<(), CrampetError> {
        PreviewAgentAccess.save_api_key(key).await
    }
    async fn remove_api_key(&self) -> Result<(), CrampetError> {
        PreviewAgentAccess.remove_api_key().await
    }
    async fn set_claude_path(&self, path: Option<&Path>) -> Result<(), CrampetError> {
        PreviewAgentAccess.set_claude_path(path).await
    }
    async fn set_claude_config_directory(
        &self,
        directory: Option<&Path>,
    ) -> Result<(), CrampetError> {
        PreviewAgentAccess
            .set_claude_config_directory(directory)
            .await
    }
    fn isolated_claude_config_directory(&self) -> Option<PathBuf> {
        PreviewAgentAccess.isolated_claude_config_directory()
    }
    async fn set_agent_variable(
        &self,
        name: &str,
        value: &str,
        is_secret: bool,
    ) -> Result<(), CrampetError> {
        PreviewAgentAccess
            .set_agent_variable(name, value, is_secret)
            .await
    }
    async fn remove_agent_variable(&self, name: &str) -> Result<(), CrampetError> {
        PreviewAgentAccess.remove_agent_variable(name).await
    }
    async fn claude_login_command(&self) -> Result<String, CrampetError> {
        PreviewAgentAccess.claude_login_command().await
    }
    async fn sign_in_with_claude(&self) -> Result<(), CrampetError> {
        PreviewAgentAccess.sign_in_with_claude().await
    }
    async fn sign_out_of_claude(&self) -> Result<(), CrampetError> {
        PreviewAgentAccess.sign_out_of_claude().await
    }
    async fn test_agent_sign_in(&self) -> Result<(), CrampetError> {
        PreviewAgentAccess.test_agent_sign_in().await
    }
}

#[async_trait]
impl ProjectConfiguring for Previews {
    async fn set_agent(
        &self,
        role: AgentRole,
        program: Option<AgentProgram>,
        model: Option<&str>,
        project: &Project,
    ) -> Result<Project, CrampetError> {
        PreviewAgentAccess
            .set_agent(role, program, model, project)
            .await
    }

    async fn set_services(
        &self,
        change: &ServicesChange,
        project: &Project,
    ) -> Result<Project, CrampetError> {
        PreviewAgentAccess.set_services(change, project).await
    }
}

/// Welcome's ports: two recent projects, a doctor with a warning, and the sample app to set up.
#[derive(Debug)]
pub struct WelcomePreview {
    fixtures: PathBuf,
}

impl WelcomePreview {
    pub(crate) fn new() -> Self {
        let fixtures = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../fixtures");
        Self {
            fixtures: fixtures.canonicalize().unwrap_or(fixtures),
        }
    }

    fn app_folder(&self) -> PathBuf {
        self.fixtures.join("sample-ios-app")
    }
}

#[async_trait]
impl ProjectOpening for WelcomePreview {
    async fn open_project(&self, _folder: &Path) -> Result<Project, CrampetError> {
        Err(read_only())
    }
}

#[async_trait]
impl RecentProjectListing for WelcomePreview {
    async fn recent_projects(&self) -> Vec<KnownProject> {
        let seen = SystemTime::now();
        vec![
            KnownProject {
                id: ProjectId::new("DDA1AF22-EE29-4753-8EE9-9C27C5640389"),
                root: self.app_folder(),
                seen_at: seen,
            },
            KnownProject {
                id: ProjectId::new("3F2504E0-4F89-41D3-9A0C-0305E82C3301"),
                root: self.fixtures.join("checkout-app"),
                seen_at: seen - Duration::from_hours(24),
            },
        ]
    }
}

#[async_trait]
impl ProjectInitializing for WelcomePreview {
    async fn inspect(&self, _root: &Path) -> Result<ProjectDescriptor, CrampetError> {
        let target = |scheme: &str, bundle: &str| {
            AppTarget::Ios(IosTarget::new(
                Container::Project("SampleApp.xcodeproj".to_owned()),
                scheme,
                bundle,
            ))
        };
        Ok(ProjectDescriptor::new(
            ProjectKind::IosNative,
            vec![
                "SampleApp.xcodeproj".to_owned(),
                "xcodebuild -list: schemes SampleApp, SampleAppUITests".to_owned(),
            ],
            vec![
                target("SampleApp", "dev.crampet.fixtures.sampleapp"),
                target(
                    "SampleApp Staging",
                    "dev.crampet.fixtures.sampleapp.staging",
                ),
            ],
        ))
    }

    async fn init_project(
        &self,
        _root: &Path,
        _target: AppTarget,
        _model: Option<&str>,
    ) -> Result<Project, CrampetError> {
        Err(read_only())
    }
}

impl Doctoring for WelcomePreview {
    fn doctor(&self) -> DoctorChecks {
        let (sender, checks) = DoctorChecks::channel();
        let passed = |item, summary: &str| Check::new(item, Status::Passed, summary);
        let mut signed_in = Check::new(
            Item::AgentSignIn,
            Status::Warned,
            "Claude answered slowly (14 s).",
        );
        signed_in.hint = Some("Check your network, then Check Again.".to_owned());
        for check in [
            passed(Item::Xcode, "Xcode 26.1 (17B55) at /Applications/Xcode.app"),
            passed(Item::Simulators, "12 iOS simulators; iPhone 17 on iOS 26.1"),
            passed(Item::DriverLocation, "In the app's resources"),
            passed(Item::Driver, "Built for Xcode 26.1"),
            passed(Item::ClaudeCode, "claude 2.1.4 at ~/.local/bin/claude"),
            signed_in,
        ] {
            let _ = sender.send(check);
        }
        checks
    }
}
