//! Fakes for heal sessions: an app whose screen the test changes, scripted Triager and Healer,
//! and a repository in memory.
#![allow(dead_code, reason = "each test binary uses some of the support")]

use std::collections::{BTreeMap, VecDeque};
use std::fmt::Write as _;
use std::fs;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::Duration;

use async_trait::async_trait;
use crampet_device::{ActionOutcome, AppState, ElementAction, ElementTarget, Method, Snapshot};
use crampet_device_test_support::{Element, ScreenOnlyDriver, stacking, ui_driver};
use crampet_engine::session_event::{HealState, SessionEntry, SessionEvent};
use crampet_engine::{Engine, HealAgents, HealBench, HealRequest, HealingAdapters, RunRequest};
use crampet_flows::{FlowPatch, StepId};
use crampet_healing::{
    Decision, FailureClass, HealOutcome, HealPatch, HealProposal, HealRecord, HealRepository,
    HealTask, HealTurn, Healer, Triage, TriageRequest, Triager,
};
use crampet_persistence::{SessionStore, SqliteHealRepository};
use crampet_primitives::error::Code;
use crampet_primitives::{CrampetError, ProjectId, Role, SessionId};
use crampet_projects::Project;
use tokio::sync::Notify;

use crate::support::runs::on_sim_1;
use crate::support::{FakePlatform, collect, engine_with, project};

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

/// An app that shows one screen of buttons whatever is tapped, until the test changes it.
#[derive(Default)]
pub struct App {
    buttons: Mutex<Vec<String>>,
    /// Shown on screen, so a tap changes it and a step needn't wait for it to.
    taps: AtomicUsize,
    pub stopped: AtomicBool,
    /// The driver fails every call, as one whose process is in trouble.
    pub broken: AtomicBool,
}

impl App {
    /// Shows these buttons, each labelled with its id.
    pub fn show(&self, buttons: &[&str]) {
        *lock(&self.buttons) = buttons.iter().map(|b| (*b).to_owned()).collect();
    }

    fn check(&self) -> Result<(), CrampetError> {
        if self.broken.load(Ordering::SeqCst) {
            return Err(CrampetError::new(Code::DriverUnavailable, "No driver"));
        }
        Ok(())
    }
}

#[async_trait]
impl ScreenOnlyDriver for App {
    async fn app_state(&self, _: &str) -> Result<AppState, CrampetError> {
        Ok(if self.stopped.load(Ordering::SeqCst) {
            AppState::NotRunning
        } else {
            AppState::Foreground
        })
    }

    async fn snapshot(&self, _: &str, generation: u64, _: bool) -> Result<Snapshot, CrampetError> {
        self.check()?;
        let mut elements: Vec<Element> = lock(&self.buttons)
            .iter()
            .map(|id| {
                Element::new(Role::Button, "Button")
                    .identifier(id)
                    .label(id)
            })
            .collect();
        let taps = self.taps.load(Ordering::SeqCst).to_string();
        elements.push(Element::new(Role::StaticText, "StaticText").label(&taps));
        Ok(stacking(&elements, &[], generation))
    }

    async fn act(
        &self,
        _: &ElementAction,
        _: &ElementTarget,
        _: &str,
        _: Duration,
    ) -> Result<ActionOutcome, CrampetError> {
        self.check()?;
        self.taps.fetch_add(1, Ordering::SeqCst);
        Ok(ActionOutcome {
            method: Method::Element,
            resolved_frame: None,
            matches: 1,
        })
    }
}

/// What the scripted Healer does in one turn.
pub enum Heal {
    /// Taps `to` where the step tapped something else.
    Tap(&'static str),
    Unreachable(&'static str),
    Fail(CrampetError),
    /// Never returns.
    Hang,
    /// The driver breaks, then it taps `to`.
    BreakThenTap(&'static str),
}

#[derive(Default)]
pub struct Script {
    pub triages: Mutex<VecDeque<Result<Triage, CrampetError>>>,
    pub heals: Mutex<VecDeque<Heal>>,
    pub requests: Mutex<Vec<TriageRequest>>,
    pub tasks: Mutex<Vec<HealTask>>,
    /// The `${vars.*}` the agents were given.
    pub variables: Mutex<BTreeMap<String, String>>,
    pub retries: Mutex<Vec<CrampetError>>,
    /// The reason every repair gives.
    pub reason: Mutex<String>,
    /// What each triage spends: turns.
    pub triage_turns: Mutex<i64>,
    pub made: AtomicUsize,
    pub stopped: AtomicUsize,
    /// Notified when a `Heal::Hang` turn starts.
    pub hanging: Notify,
    pub records: Mutex<BTreeMap<String, HealRecord>>,
    pub proposals: Mutex<Vec<HealProposal>>,
    /// Makes storing a proposal fail.
    pub refuses_proposals: AtomicBool,
    /// Where heals are recorded instead of in memory.
    pub repository: Mutex<Option<Arc<dyn HealRepository>>>,
}

impl Script {
    pub fn triage(&self, class: FailureClass, confidence: f64, rationale: &str) {
        lock(&self.triages).push_back(Triage::new(class, confidence, rationale));
    }

    pub fn drift(&self) {
        self.triage(FailureClass::Drift, 0.9, "The button was renamed");
    }

    pub fn heal(&self, heal: Heal) {
        lock(&self.heals).push_back(heal);
    }

    pub fn record(&self, session: &SessionId) -> HealRecord {
        lock(&self.records)[&session.to_string()].clone()
    }
}

/// The patch that makes the step tap the button `to`.
fn retap(task_step: &StepId, to: &str) -> serde_json::Value {
    serde_json::json!([{
        "op": "replace",
        "path": format!("/steps/{{id={}}}/tapOn/selector", task_step.as_str()),
        "value": { "id": to },
    }])
}

pub struct Fakes(pub Arc<Script>);

struct Agents {
    script: Arc<Script>,
    bench: HealBench,
    app: Arc<App>,
}

struct FakeHealing {
    script: Arc<Script>,
    app: Arc<App>,
}

#[async_trait]
impl HealingAdapters for FakeHealing {
    fn repository(&self) -> Result<Arc<dyn HealRepository>, CrampetError> {
        Ok(match lock(&self.script.repository).as_ref() {
            Some(repository) => Arc::clone(repository),
            None => Arc::new(Fakes(Arc::clone(&self.script))),
        })
    }

    async fn agents(&self, bench: HealBench) -> Result<Box<dyn HealAgents>, CrampetError> {
        self.script.made.fetch_add(1, Ordering::SeqCst);
        lock(&self.script.variables).clone_from(&bench.variables);
        Ok(Box::new(Agents {
            script: Arc::clone(&self.script),
            bench,
            app: Arc::clone(&self.app),
        }))
    }
}

#[async_trait]
impl HealAgents for Agents {
    fn triager(&self) -> &dyn Triager {
        self
    }

    fn healer(&self) -> &dyn Healer {
        self
    }

    async fn stop(&self) {
        self.script.stopped.fetch_add(1, Ordering::SeqCst);
    }
}

#[async_trait]
impl Triager for Agents {
    async fn triage(&self, request: TriageRequest) -> Result<Triage, CrampetError> {
        lock(&self.script.requests).push(request);
        self.bench.log.started("triage", "haiku");
        self.bench
            .log
            .spent("triage", *lock(&self.script.triage_turns), 0.25);
        lock(&self.script.triages)
            .pop_front()
            .expect("a scripted triage")
    }
}

#[async_trait]
impl Healer for Agents {
    async fn heal(&self, turn: HealTurn, _: &SessionId) -> Result<HealOutcome, CrampetError> {
        match turn {
            HealTurn::Start(task) => lock(&self.script.tasks).push(*task),
            HealTurn::Retry(error) => lock(&self.script.retries).push(error),
        }
        let task = lock(&self.script.tasks).last().expect("started").clone();
        let heal = lock(&self.script.heals)
            .pop_front()
            .expect("a scripted heal");
        self.bench.log.said("healer", "Looking for the button");
        self.bench.log.spent("healer", 2, 0.5);
        let operations = match heal {
            Heal::Tap(to) => retap(&task.step, to),
            Heal::BreakThenTap(to) => {
                self.app.broken.store(true, Ordering::SeqCst);
                retap(&task.step, to)
            }
            Heal::Unreachable(tried) => {
                return Ok(HealOutcome::Unreachable {
                    tried: tried.to_owned(),
                });
            }
            Heal::Fail(error) => return Err(error),
            Heal::Hang => {
                self.script.hanging.notify_one();
                return std::future::pending().await;
            }
        };
        let patch: FlowPatch = serde_json::from_value(operations).expect("a patch");
        let patch = HealPatch::new(patch, &task.flow, HealPatch::DEFAULT_MAX_OPERATIONS)
            .expect("a patch a heal may propose");
        Ok(HealOutcome::Repaired {
            patch: Box::new(patch),
            reason: lock(&self.script.reason).clone(),
        })
    }
}

#[async_trait]
impl HealRepository for Fakes {
    async fn insert(&self, heal: &HealRecord) -> Result<(), CrampetError> {
        lock(&self.0.records).insert(heal.id.to_string(), heal.clone());
        Ok(())
    }

    async fn finish(
        &self,
        heal: &HealRecord,
        proposal: Option<&HealProposal>,
    ) -> Result<(), CrampetError> {
        if proposal.is_some() && self.0.refuses_proposals.load(Ordering::SeqCst) {
            return Err(CrampetError::new(Code::StorageFailed, "The disk is full"));
        }
        lock(&self.0.records).insert(heal.id.to_string(), heal.clone());
        lock(&self.0.proposals).extend(proposal.cloned());
        Ok(())
    }

    async fn heals(&self, _: &ProjectId) -> Result<Vec<HealRecord>, CrampetError> {
        Ok(lock(&self.0.records).values().cloned().collect())
    }

    async fn heal(&self, id: &SessionId) -> Result<Option<HealRecord>, CrampetError> {
        Ok(lock(&self.0.records).get(&id.to_string()).cloned())
    }

    async fn proposal(&self, id: &SessionId) -> Result<Option<HealProposal>, CrampetError> {
        Ok(lock(&self.0.proposals)
            .iter()
            .find(|p| p.id == *id)
            .cloned())
    }

    async fn decide(&self, _: &SessionId, _: Decision) -> Result<(), CrampetError> {
        Err(CrampetError::new(Code::Unsupported, "No heal decides"))
    }
}

/// A flow that taps each of `buttons` in turn.
pub fn tapping(id: &str, buttons: &[&str]) -> String {
    let mut steps = String::new();
    for (index, button) in buttons.iter().enumerate() {
        let number = index + 1;
        let _ = write!(
            steps,
            "  - id: s{number}
    intent: Tap {button}
    tapOn:
      selector: {{ id: \"{button}\" }}
    timeoutMs: 200
"
        );
    }
    format!("crampet: 0\nid: {id}\nname: {id}\nintent: Check {id}\nsteps:\n{steps}")
}

/// A project on a fake platform whose app is `app`, with scripted agents.
pub struct Heals {
    pub engine: Engine,
    pub platform: FakePlatform,
    pub project: Project,
    pub app: Arc<App>,
    pub script: Arc<Script>,
}

impl Heals {
    /// The project's flows by id, and the buttons the app shows.
    pub async fn new(flows: &[(&str, String)], buttons: &[&str]) -> Self {
        Self::configured(flows, buttons, None).await
    }

    /// `new`, with `staging` as the project's `env/staging.env`.
    pub async fn configured(
        flows: &[(&str, String)],
        buttons: &[&str],
        staging: Option<&str>,
    ) -> Self {
        let app = Arc::new(App::default());
        app.show(buttons);
        let platform = FakePlatform::new(ui_driver(&app), None, false, None);
        let script = Arc::new(Script::default());
        "The button was renamed".clone_into(&mut lock(&script.reason));
        let engine = engine_with(platform.adapters().with_healing(FakeHealing {
            script: Arc::clone(&script),
            app: Arc::clone(&app),
        }));
        let files = flows
            .iter()
            .map(|(id, text)| (format!("{id}.flow.yaml"), text.clone()))
            .collect();
        let root = project(staging, &files);
        let project = engine.open_project(&root).await.unwrap();
        Self {
            engine,
            platform,
            project,
            app,
            script,
        }
    }

    /// Sets `defaults.retries` in the project's `crampet.yaml`.
    pub fn retries_by_default(&self, retries: u32) {
        let file = self.project.root.join(".crampet/crampet.yaml");
        let mut yaml = fs::read_to_string(&file).unwrap();
        writeln!(yaml, "defaults: {{ retries: {retries} }}").unwrap();
        fs::write(&file, yaml).unwrap();
    }

    /// Where the store keeps the project's session folders.
    pub fn sessions_folder(&self) -> PathBuf {
        let folder = SessionStore::new(&self.engine.configuration().store)
            .folder(&SessionId::new(), self.project.id());
        folder.path().parent().unwrap().to_owned()
    }

    /// Records heals in the engine's store, as a live platform does, instead of in memory.
    pub fn record_on_disk(&self) {
        let repository = SqliteHealRepository::new(
            self.engine.index().unwrap(),
            SessionStore::new(&self.engine.configuration().store),
        );
        *lock(&self.script.repository) = Some(Arc::new(repository));
    }

    /// Runs the flows `ids` and returns what there is to heal.
    pub async fn run(&self, ids: &[&str], request: RunRequest) -> Vec<HealRequest> {
        let run = self
            .engine
            .start_run(
                &self.project,
                RunRequest {
                    flows: ids.iter().map(|id| (*id).into()).collect(),
                    ..request
                },
            )
            .await
            .unwrap();
        collect(self.engine.events(&run.session, 1).await).await;
        self.engine
            .heal_requests(&self.project, &run.run)
            .await
            .unwrap()
    }

    /// The first cause of a run of `ids`.
    pub async fn failure(&self, ids: &[&str]) -> HealRequest {
        let mut requests = self.run(ids, on_sim_1()).await;
        let mut request = requests.remove(0);
        request.device = on_sim_1().device;
        request
    }

    pub async fn start(&self, request: HealRequest) -> SessionId {
        self.engine
            .start_heal(&self.project, request)
            .await
            .unwrap()
            .session
    }

    /// Heals `request` to the end.
    pub async fn healed(&self, request: HealRequest) -> Healed {
        let session = self.start(request).await;
        self.ended(session).await
    }

    pub async fn ended(&self, session: SessionId) -> Healed {
        let entries = collect(self.engine.events(&session, 1).await).await;
        let folder = self
            .engine
            .evidence(&session)
            .await
            .unwrap()
            .files
            .into_iter()
            .map(|file| file.path)
            .collect();
        Healed {
            session,
            entries,
            evidence: folder,
        }
    }

    pub fn flow_file(&self, id: &str) -> String {
        fs::read_to_string(
            self.project
                .root
                .join(".crampet/flows")
                .join(format!("{id}.flow.yaml")),
        )
        .unwrap()
    }
}

/// A heal session that has ended.
pub struct Healed {
    pub session: SessionId,
    pub entries: Vec<SessionEntry>,
    /// Its evidence files' paths.
    pub evidence: Vec<String>,
}

impl Healed {
    pub fn state(&self) -> HealState {
        match self.entries.last().map(|entry| &entry.event) {
            Some(SessionEvent::HealStateChanged { state, .. }) => *state,
            other => panic!("not ended by a state change: {other:?}"),
        }
    }

    pub fn error(&self) -> Option<Code> {
        match self.entries.last().map(|entry| &entry.event) {
            Some(SessionEvent::HealStateChanged { error, .. }) => {
                error.as_ref().map(|error| error.code)
            }
            _ => None,
        }
    }

    pub fn states(&self) -> Vec<HealState> {
        self.entries
            .iter()
            .filter_map(|entry| match entry.event {
                SessionEvent::HealStateChanged { state, .. } => Some(state),
                _ => None,
            })
            .collect()
    }

    pub fn needs_human(&self) -> &str {
        self.entries
            .iter()
            .find_map(|entry| match &entry.event {
                SessionEvent::HealNeedsHuman { reason } => Some(reason.as_str()),
                _ => None,
            })
            .expect("a healNeedsHuman")
    }
}
