//! Authoring sessions on a fake platform with scripted agents:
//! every state from the intent to the saved flow, driven through `reply` as `crampet author`
//! drives it, and what the log, `trace.json` and the project's flows hold afterwards.

mod support;

use std::collections::{BTreeMap, HashMap, VecDeque};
use std::fs;
use std::future::Future;
use std::pin::Pin;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, SystemTime};

use async_trait::async_trait;
use crampet_agents::claude_code::{
    Content, Conversation, McpServer, McpServerStatus, Session, Subtype, TerminalReason, Usage,
};
use crampet_agents::{AgentBackend, ClaudeCodeEvent, ClaudeCodeResult, EventHandler, Turn};
use crampet_device::trace::Entry;
use crampet_device::{
    ActionOutcome, AppState, DeviceFrame, ElementAction, ElementTarget, Snapshot,
};
use crampet_device_test_support::{Element, ScreenOnlyDriver, ScriptedDriver, ui_driver};
use crampet_engine::evals::{EvalIntent, IntentReport};
use crampet_engine::session_event::{AuthoringState, FlowText, LogLevel, PlanRecord};
use crampet_engine::session_event::{SessionEntry, SessionEvent};
use crampet_engine::{AuthoringReply, AuthoringRequest, Engine, EventStream};

use crampet_flows::Flow;
use crampet_persistence::SessionFolder;
use crampet_primitives::error::Code;
use crampet_primitives::{CrampetError, FlowId, Role, SessionId, Size};
use crampet_projects::Project;
use serde_json::{Value, json};
use support::{FakePlatform, PROJECT_ID, collect, engine_with, folder, sim_1};

// The script

type OperatorTurn = fn(Client, Issues) -> Pin<Box<dyn Future<Output = ()> + Send>>;

/// What a scripted turn found wrong: a panic in the backend would only stall the session.
#[derive(Clone, Default)]
struct Issues(Arc<Mutex<Vec<String>>>);

impl Issues {
    fn expect(&self, holds: bool, what: &str) {
        if !holds {
            lock(&self.0).push(what.to_owned());
        }
    }

    fn all(&self) -> Vec<String> {
        lock(&self.0).clone()
    }
}

fn lock<T>(mutex: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

#[derive(Default)]
struct Script {
    plans: VecDeque<String>,
    reviews: VecDeque<String>,
    turns: VecDeque<OperatorTurn>,
    received: Vec<Turn>,
}

/// An agent backend that plays a script per role, recognised by its working directory: the
/// Planner's answers and the Synthesiser pass's in turn, and Operator turns that call Crampet's
/// tools over MCP as `claude` would, through the turn's endpoint.
#[derive(Clone, Default)]
struct ScriptedAgents {
    script: Arc<Mutex<Script>>,
    issues: Issues,
}

impl std::fmt::Debug for ScriptedAgents {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str("ScriptedAgents")
    }
}

impl ScriptedAgents {
    /// `reviews`: the Synthesiser pass's; once they run out, an answer that isn't a patch.
    fn new(plans: &[&str], reviews: &[&str], turns: Vec<OperatorTurn>) -> Self {
        let owned = |texts: &[&str]| texts.iter().map(|text| (*text).to_owned()).collect();
        Self {
            script: Arc::new(Mutex::new(Script {
                plans: owned(plans),
                reviews: owned(reviews),
                turns: turns.into(),
                received: Vec::new(),
            })),
            issues: Issues::default(),
        }
    }

    fn turns_of(&self, role: &str) -> Vec<Turn> {
        lock(&self.script)
            .received
            .iter()
            .filter(|turn| {
                turn.working_directory.file_name().and_then(|n| n.to_str()) == Some(role)
            })
            .cloned()
            .collect()
    }
}

fn scripted(text: Option<&str>, structured_output: Option<&str>) -> ClaudeCodeResult {
    ClaudeCodeResult {
        session_id: "abc".to_owned(),
        subtype: Some(Subtype::SUCCESS),
        is_error: false,
        text: text.map(str::to_owned),
        structured_output: structured_output.map(|output| output.as_bytes().to_vec()),
        cost_usd: 0.01,
        turns: 2,
        duration: Duration::from_secs(3),
        usage: Usage {
            input_tokens: 1,
            output_tokens: 1,
            cache_creation_input_tokens: 0,
            cache_read_input_tokens: 0,
        },
        terminal_reason: Some(TerminalReason::COMPLETED),
        permission_denials: 0,
    }
}

fn started(tools: Vec<String>, mcp_servers: BTreeMap<String, McpServerStatus>) -> ClaudeCodeEvent {
    ClaudeCodeEvent::Started(Session {
        id: "abc".to_owned(),
        model: Some("claude-sonnet-5-5".into()),
        version: Some("2.1.289".to_owned()),
        tools,
        mcp_servers,
        capabilities: Vec::new(),
        plugins: Vec::new(),
        api_key_source: Some("none".to_owned()),
    })
}

/// A structured role's events, as `claude` reports them around its one answer.
async fn single_call(result: ClaudeCodeResult, on_event: &EventHandler) -> ClaudeCodeResult {
    on_event(started(Vec::new(), [].into())).await;
    on_event(ClaudeCodeEvent::Finished(result.clone())).await;
    result
}

#[async_trait]
impl AgentBackend for ScriptedAgents {
    async fn run(&self, turn: Turn) -> Result<ClaudeCodeResult, CrampetError> {
        self.run_with_events(turn, crampet_agents::no_events())
            .await
    }

    async fn run_with_events(
        &self,
        turn: Turn,
        on_event: EventHandler,
    ) -> Result<ClaudeCodeResult, CrampetError> {
        let role = turn
            .working_directory
            .file_name()
            .and_then(|name| name.to_str())
            .unwrap_or_default()
            .to_owned();
        lock(&self.script).received.push(turn.clone());
        match role.as_str() {
            "planner" => {
                let plan = lock(&self.script).plans.pop_front();
                let result = scripted(None, Some(plan.as_deref().unwrap_or("{}")));
                Ok(single_call(result, &on_event).await)
            }
            "synthesizer" => {
                let review = lock(&self.script).reviews.pop_front();
                let result = scripted(None, Some(review.as_deref().unwrap_or(r#"{"nope":1}"#)));
                Ok(single_call(result, &on_event).await)
            }
            _ => {
                let next = lock(&self.script).turns.pop_front();
                let (Some(server), Some(next)) = (turn.mcp_server.clone(), next) else {
                    return Ok(scripted(Some("I have nothing to do."), None));
                };
                on_event(started(
                    vec!["mcp__crampet__observe".to_owned()],
                    [(server.name.clone(), McpServerStatus::CONNECTED)].into(),
                ))
                .await;
                on_event(ClaudeCodeEvent::Assistant(vec![Content::Text(
                    "Looking at the screen.".to_owned(),
                )]))
                .await;
                let client = Client::connected(&server).await;
                next(client, self.issues.clone()).await;
                Ok(scripted(Some("Done."), None))
            }
        }
    }
}

/// An MCP client over HTTP, as `claude` connects to a tool session.
struct Client {
    http: reqwest::Client,
    url: String,
    token: String,
    next_id: AtomicU64,
}

impl Client {
    async fn connected(server: &McpServer) -> Self {
        let client = Self {
            http: reqwest::Client::new(),
            url: server.url.clone(),
            token: server.token.clone(),
            next_id: AtomicU64::new(1),
        };
        client
            .request(
                "initialize",
                json!({"protocolVersion": "2025-06-18", "capabilities": {},
                       "clientInfo": {"name": "test", "version": "1"}}),
            )
            .await;
        client
            .post(&json!({"jsonrpc": "2.0", "method": "notifications/initialized"}))
            .await;
        client
    }

    async fn post(&self, message: &Value) -> Value {
        let response = self
            .http
            .post(&self.url)
            .header("Authorization", format!("Bearer {}", self.token))
            .header("Content-Type", "application/json")
            .header("Accept", "application/json, text/event-stream")
            .header("MCP-Protocol-Version", "2025-06-18")
            .body(message.to_string())
            .send()
            .await
            .unwrap();
        serde_json::from_slice(&response.bytes().await.unwrap()).unwrap_or(Value::Null)
    }

    async fn request(&self, method: &str, params: Value) -> Value {
        let id = self.next_id.fetch_add(1, Ordering::Relaxed);
        self.post(&json!({"jsonrpc": "2.0", "id": id, "method": method, "params": params}))
            .await
    }

    /// Calls `tool` and returns its text, whether or not it's an error result.
    async fn call(&self, tool: &str, arguments: Value) -> String {
        let response = self
            .request("tools/call", json!({"name": tool, "arguments": arguments}))
            .await;
        response["result"]["content"]
            .as_array()
            .map_or_else(String::new, |content| {
                content
                    .iter()
                    .filter_map(|block| block["text"].as_str())
                    .collect::<Vec<_>>()
                    .join("\n")
            })
    }
}

/// The Planner's answer: one step, after `app.home`, with one question.
fn plan(intent: &str) -> String {
    format!(
        r#"{{"intents":["{intent}"],"reusedFlows":["app.home"],"vars":["TEST_USER_EMAIL"],"secrets":[],"openQuestions":["Which account?"]}}"#
    )
}

/// The welcome screen: e2 the greeting, e3 Continue, the same after every tap.
fn screen() -> Vec<Element> {
    vec![
        Element::new(Role::StaticText, "StaticText")
            .identifier("home.greeting")
            .label("Welcome"),
        Element::new(Role::Button, "Button")
            .identifier("home.continue")
            .label("Continue"),
    ]
}

fn ask_to_continue(client: Client, issues: Issues) -> Pin<Box<dyn Future<Output = ()> + Send>> {
    Box::pin(async move {
        client.call("observe", json!({})).await;
        let refused = client.call("tap", json!({"ref": "e3"})).await;
        issues.expect(
            refused.contains("CONFIRMATION_REQUIRED"),
            &format!("The tap should be refused: {refused}"),
        );
        client
            .call("ask_user", json!({"question": "May I tap Continue?"}))
            .await;
    })
}

fn continue_and_finish(client: Client, issues: Issues) -> Pin<Box<dyn Future<Output = ()> + Send>> {
    Box::pin(async move {
        let tapped = client.call("tap", json!({"ref": "e3"})).await;
        issues.expect(
            tapped.starts_with("Tapped e3."),
            &format!("The tap should go through: {tapped}"),
        );
        client
            .call("mark_step", json!({"intent": "Tap Continue"}))
            .await;
        client
            .call(
                "finish",
                json!({"summary": "Home greets the user", "assertions": [
                    {"intent": "The greeting shows", "ref": "e2", "check": "text", "text": "Welcome"}
                ]}),
            )
            .await;
    })
}

fn tap_and_finish(client: Client, _: Issues) -> Pin<Box<dyn Future<Output = ()> + Send>> {
    Box::pin(async move {
        client.call("observe", json!({})).await;
        client.call("tap", json!({"ref": "e3"})).await;
        client
            .call("mark_step", json!({"intent": "Tap Continue"}))
            .await;
        client
            .call("finish", json!({"summary": "Tapped Continue"}))
            .await;
    })
}

/// One Operator turn that taps Continue and finishes, for a project where Continue isn't
/// dangerous.
fn walk_to_continue() -> ScriptedAgents {
    ScriptedAgents::new(&[&plan("Tap Continue")], &[], vec![tap_and_finish])
}

/// Renames the tap and adds a check that the greeting shows.
const REVIEW: &str = r#"{"operations":[{"op":"replace","path":"/steps/{id=s2}/intent","value":"Continue past the welcome"},{"op":"add","path":"/steps/-","value":{"id":"a1","intent":"The greeting shows","assertVisible":{"selector":{"id":"home.greeting"}}}}]}"#;

// The fakes

/// The scripted screens, always in the foreground.
struct ForegroundDriver(ScriptedDriver);

#[async_trait]
impl ScreenOnlyDriver for ForegroundDriver {
    async fn app_state(&self, _: &str) -> Result<AppState, CrampetError> {
        Ok(AppState::Foreground)
    }

    async fn snapshot(
        &self,
        app_id: &str,
        generation: u64,
        including_system_surfaces: bool,
    ) -> Result<Snapshot, CrampetError> {
        self.0
            .snapshot(app_id, generation, including_system_surfaces)
            .await
    }

    async fn act(
        &self,
        action: &ElementAction,
        target: &ElementTarget,
        app_id: &str,
        timeout: Duration,
    ) -> Result<ActionOutcome, CrampetError> {
        self.0.act(action, target, app_id, timeout).await
    }
}

fn foreground() -> ForegroundDriver {
    ForegroundDriver(ScriptedDriver::new(vec![screen()]))
}

/// A driver whose `failing`-th action throws, as a tap the driver can't do would.
struct FailingDriver {
    driver: ForegroundDriver,
    failing: usize,
    acted: Mutex<usize>,
}

#[async_trait]
impl ScreenOnlyDriver for FailingDriver {
    async fn app_state(&self, _: &str) -> Result<AppState, CrampetError> {
        Ok(AppState::Foreground)
    }

    async fn snapshot(
        &self,
        app_id: &str,
        generation: u64,
        including_system_surfaces: bool,
    ) -> Result<Snapshot, CrampetError> {
        self.driver
            .snapshot(app_id, generation, including_system_surfaces)
            .await
    }

    async fn act(
        &self,
        action: &ElementAction,
        target: &ElementTarget,
        app_id: &str,
        timeout: Duration,
    ) -> Result<ActionOutcome, CrampetError> {
        let count = {
            let mut acted = lock(&self.acted);
            *acted += 1;
            *acted
        };
        if count == self.failing {
            return Err(CrampetError::new(Code::XctestException, "The tap threw"));
        }
        self.driver.act(action, target, app_id, timeout).await
    }
}

/// A driver that also takes pictures of the screen, all the same.
struct FramingDriver(ForegroundDriver);

const JPEG: [u8; 4] = [0xFF, 0xD8, 0xFF, 0xD9];

#[async_trait]
impl ScreenOnlyDriver for FramingDriver {
    async fn app_state(&self, _: &str) -> Result<AppState, CrampetError> {
        Ok(AppState::Foreground)
    }

    async fn snapshot(
        &self,
        app_id: &str,
        generation: u64,
        including_system_surfaces: bool,
    ) -> Result<Snapshot, CrampetError> {
        self.0
            .snapshot(app_id, generation, including_system_surfaces)
            .await
    }

    async fn act(
        &self,
        action: &ElementAction,
        target: &ElementTarget,
        app_id: &str,
        timeout: Duration,
    ) -> Result<ActionOutcome, CrampetError> {
        self.0.act(action, target, app_id, timeout).await
    }

    async fn screen_frame(&self, _: f64) -> Result<DeviceFrame, CrampetError> {
        Ok(DeviceFrame {
            jpeg: JPEG.to_vec(),
            size: Size {
                width: 1.0,
                height: 2.0,
            },
            captured_at: SystemTime::now(),
        })
    }
}

/// A project on the welcome screen, its last line of `crampet.yaml` `config`.
async fn set_up(
    agents: &ScriptedAgents,
    config: &str,
    ui: Arc<dyn crampet_device::UiDriver>,
) -> (Engine, FakePlatform, Project) {
    let platform = FakePlatform::new(ui, None, false, None);
    let engine = engine_with(platform.adapters().with_agents(agents.clone()));
    let root = folder();
    let directory = root.join(".crampet");
    fs::create_dir_all(directory.join("env")).unwrap();
    fs::create_dir_all(directory.join("flows/app")).unwrap();
    fs::write(
        directory.join("crampet.yaml"),
        format!(
            "crampet: 0
project:
  id: {PROJECT_ID}
targets:
  ios: {{ project: App.xcodeproj, scheme: App, bundleId: com.example.app }}
environments:
  staging: {{ vars: [TEST_USER_EMAIL], secrets: [PIN] }}
{config}

"
        ),
    )
    .unwrap();
    fs::write(
        directory.join("env/staging.env"),
        "TEST_USER_EMAIL=qa@example.com\nSECRET_PIN=482915\n",
    )
    .unwrap();
    fs::write(
        directory.join("flows/app/home.flow.yaml"),
        "crampet: 0
id: app.home
name: Home
intent: The app opens on its welcome
steps:
  - id: s1
    intent: The greeting shows
    assertVisible:
      selector: { id: \"home.greeting\" }
",
    )
    .unwrap();
    let project = engine.open_project(&root).await.unwrap();
    (engine, platform, project)
}

const DANGEROUS_CONTINUE: &str = "dangerousLabels: [Continue]";

fn request(intent: &str, environment: Option<&str>) -> AuthoringRequest {
    AuthoringRequest {
        environment: environment.map(str::to_owned),
        device: Some(sim_1()),
        ..AuthoringRequest::new(intent)
    }
}

/// Reads one session's stream a state at a time.
struct Follower(EventStream);

#[derive(Debug, Default)]
struct Read {
    entries: Vec<SessionEntry>,
}

impl Read {
    fn events(&self) -> Vec<SessionEvent> {
        self.entries
            .iter()
            .map(|entry| entry.event.clone())
            .collect()
    }

    fn plans(&self) -> Vec<PlanRecord> {
        self.events()
            .into_iter()
            .filter_map(|event| match event {
                SessionEvent::PlanProposed { plan } | SessionEvent::PlanEdited { plan } => {
                    Some(plan)
                }
                _ => None,
            })
            .collect()
    }

    fn drafts(&self) -> Vec<FlowText> {
        self.events()
            .into_iter()
            .filter_map(|event| match event {
                SessionEvent::DraftSynthesized { flow, .. } => Some(flow),
                _ => None,
            })
            .collect()
    }

    /// Each verification run as `<attempt> <run>/<runs> <status>`.
    fn runs(&self) -> Vec<String> {
        self.events()
            .into_iter()
            .filter_map(|event| match event {
                SessionEvent::DraftVerified {
                    attempt,
                    run,
                    runs,
                    result,
                } => Some(format!(
                    "{attempt} {run}/{runs} {}",
                    serde_json::to_value(result.status)
                        .unwrap()
                        .as_str()
                        .unwrap()
                )),
                _ => None,
            })
            .collect()
    }
}

impl Follower {
    /// The entries up to the one that moves the session to `state`, that one included.
    async fn until(&mut self, state: AuthoringState) -> Read {
        let mut read = Read::default();
        while let Some(entry) = self.0.next().await {
            let entry = entry.unwrap();
            let reached = match &entry.event {
                SessionEvent::AuthoringStateChanged { state, error } => {
                    Some((*state, error.clone()))
                }
                _ => None,
            };
            read.entries.push(entry);
            if let Some((reached, error)) = reached {
                if reached == state {
                    return read;
                }
                assert!(
                    !reached.is_terminal(),
                    "Ended {reached:?} before {state:?}: {error:?}"
                );
            }
        }
        panic!("The stream ended before {state:?}");
    }

    async fn until_the_end(&mut self) -> Read {
        let mut read = Read::default();
        while let Some(entry) = self.0.next().await {
            read.entries.push(entry.unwrap());
        }
        read
    }
}

async fn follow(engine: &Engine, session: &SessionId) -> Follower {
    Follower(engine.events(session, 1).await)
}

/// Its case's name, and an authoring state change's state.
fn kind(event: &SessionEvent) -> String {
    let value = serde_json::to_value(event).unwrap();
    let (name, payload) = value.as_object().unwrap().iter().next().unwrap();
    if name == "authoringStateChanged" {
        format!("state {}", payload["state"].as_str().unwrap())
    } else {
        name.clone()
    }
}

fn answering(plan: &PlanRecord) -> AuthoringReply {
    AuthoringReply::EditPlan(plan.answering(&HashMap::from([(
        "Which account?".to_owned(),
        "The default one".to_owned(),
    )])))
}

async fn within_a_minute<T>(test: impl Future<Output = T>) -> T {
    tokio::time::timeout(Duration::from_secs(60), test)
        .await
        .expect("The test should finish within a minute")
}

// A whole session

#[tokio::test(flavor = "multi_thread")]
#[expect(clippy::too_many_lines, reason = "one session, step by step")]
async fn a_session_goes_from_the_intent_to_a_saved_flow() {
    within_a_minute(async {
        let agents = ScriptedAgents::new(
            &[&plan("Continue past the welcome"), &plan("Tap Continue")],
            &[],
            vec![ask_to_continue, continue_and_finish],
        );
        let (engine, platform, project) = set_up(
            &agents,
            DANGEROUS_CONTINUE,
            ui_driver(&Arc::new(foreground())),
        )
        .await;

        let handle = engine
            .start_authoring(
                &project,
                AuthoringRequest {
                    launch_arguments: vec!["-skipLogin".to_owned()],
                    ..request("Continue past the welcome", Some("staging"))
                },
            )
            .await
            .unwrap();
        assert_eq!(
            handle.flow_id.as_str(),
            "authored.continue-past-the-welcome"
        );
        let session = handle.session;
        let mut log = follow(&engine, &session).await;

        // The plan: sent back once, then answered and approved.
        let proposed = log.until(AuthoringState::AwaitingPlanReview).await;
        assert!(
            proposed
                .events()
                .iter()
                .any(|event| matches!(event, SessionEvent::PlanProposed { .. }))
        );
        assert!(
            engine
                .reply(&session, AuthoringReply::ApprovePlan)
                .await
                .is_err()
        );
        engine
            .reply(
                &session,
                AuthoringReply::RevisePlan {
                    feedback: "Say what the step taps".to_owned(),
                },
            )
            .await
            .unwrap();
        let revised = log.until(AuthoringState::AwaitingPlanReview).await;
        let plan = revised.plans().last().cloned().unwrap();
        assert_eq!(plan.intents, ["Tap Continue"]);
        engine.reply(&session, answering(&plan)).await.unwrap();
        engine
            .reply(&session, AuthoringReply::ApprovePlan)
            .await
            .unwrap();

        // The Operator is refused the dangerous tap and asks; the answer allows it once.
        let asked = log.until(AuthoringState::NeedsInput).await;
        assert!(asked.events().contains(&SessionEvent::QuestionAsked {
            question: "May I tap Continue?".to_owned(),
            confirms: vec!["Continue".to_owned()],
        }));
        assert!(asked.events().contains(&SessionEvent::AgentStarted {
            role: "operator".to_owned(),
            model: "claude-sonnet-5-5".to_owned(),
        }));
        engine
            .reply(
                &session,
                AuthoringReply::Answer {
                    answer: "Yes, go ahead".to_owned(),
                    confirming: true,
                },
            )
            .await
            .unwrap();

        let recorded = log.until(AuthoringState::AwaitingReview).await;
        assert!(
            recorded
                .events()
                .contains(&SessionEvent::ExplorationFinished {
                    summary: "Home greets the user".to_owned(),
                    assertions: vec!["The greeting shows".to_owned()],
                })
        );
        assert!(recorded.events().contains(&SessionEvent::TraceStepMarked {
            intent: "Tap Continue".to_owned(),
            assertions: Vec::new(),
        }));
        engine
            .reply(&session, AuthoringReply::ApproveRecording)
            .await
            .unwrap();

        // The Synthesiser pass's answer isn't a patch: the deterministic draft is verified and
        // saved.
        let verified = log.until(AuthoringState::AwaitingSave).await;
        let draft = verified.drafts().last().cloned().unwrap();
        assert_eq!(draft.id, handle.flow_id);
        assert!(draft.text.contains("ref: app.home"), "{}", draft.text);
        assert!(draft.text.contains("home.continue"), "{}", draft.text);
        let warnings: Vec<String> = verified
            .events()
            .into_iter()
            .filter_map(|event| match event {
                SessionEvent::Log {
                    level: LogLevel::Warning,
                    message,
                } => Some(message),
                _ => None,
            })
            .collect();
        assert!(
            warnings
                .iter()
                .any(|warning| warning.contains("Synthesiser pass")),
            "{warnings:?}"
        );
        // Golden takes `defaults.verificationRuns` (3) clean runs in a row.
        assert_eq!(
            verified.runs(),
            ["1 1/3 passed", "1 2/3 passed", "1 3/3 passed"]
        );

        engine.reply(&session, AuthoringReply::Save).await.unwrap();
        let done = log.until_the_end().await;
        assert_eq!(
            done.events().last(),
            Some(&SessionEvent::AuthoringStateChanged {
                state: AuthoringState::Done,
                error: None
            })
        );
        let (saved_id, saved_path) = done
            .events()
            .into_iter()
            .find_map(|event| match event {
                SessionEvent::FlowSaved { flow_id, path } => Some((flow_id, path)),
                _ => None,
            })
            .unwrap();
        assert_eq!(saved_id, handle.flow_id);
        let file = project.root.join(".crampet/flows").join(&saved_path);
        assert_eq!(fs::read_to_string(file).unwrap(), draft.text);

        // The whole log, in order, by kind.
        let kinds: Vec<String> = [&proposed, &revised, &asked, &recorded, &verified, &done]
            .iter()
            .flat_map(|read| read.entries.iter().map(|entry| kind(&entry.event)))
            .collect();
        let mut expected = vec![
            "authoringStarted",
            "state planning",
            "agentStarted",
            "agentSpent",
            "planProposed",
            "state awaitingPlanReview",
            "planRevisionRequested",
            "state planning",
            "agentStarted",
            "agentSpent",
            "planProposed",
            "state awaitingPlanReview",
            "planEdited",
            "planApproved",
            "state preparing",
            "artifactCreated",
            "state exploring",
            "agentStarted",
            "agentSaid",
            "agentSpent",
            "traceAction",
            "questionAsked",
            "state needsInput",
            "questionAnswered",
            "state exploring",
            "agentStarted",
            "agentSaid",
            "agentSpent",
            "traceAction",
            "traceStepMarked",
            "traceFinished",
            "explorationFinished",
            "state awaitingReview",
            "recordingApproved",
            "state synthesizing",
            "agentStarted",
            "agentSpent",
            "log",
            "draftSynthesized",
            "state verifying",
        ];
        for _ in 0..3 {
            expected.extend([
                "artifactCreated",
                "artifactCreated",
                "artifactCreated",
                "draftVerified",
            ]);
        }
        expected.extend(["state awaitingSave", "flowSaved", "state done"]);
        assert_eq!(kinds, expected);

        // Every role's model and spend, as the eval report reads them from the log.
        let entries: Vec<SessionEntry> = [&proposed, &revised, &asked, &recorded, &verified, &done]
            .iter()
            .flat_map(|read| read.entries.iter().cloned())
            .collect();
        let report = IntentReport::from_entries(
            &EvalIntent {
                id: "continue".to_owned(),
                intent: "Tap Continue".to_owned(),
                launch_arguments: Vec::new(),
            },
            &entries,
        );
        let roles = ["operator", "planner", "synthesizer"];
        assert_eq!(report.models.keys().collect::<Vec<_>>(), roles);
        // Two calls each but the Synthesiser pass's one, 2 turns and $0.01 a call.
        let spent: Vec<(&str, i64)> = report
            .roles
            .iter()
            .map(|(role, spend)| (role.as_str(), spend.turns))
            .collect();
        assert_eq!(spent, [("operator", 4), ("planner", 4), ("synthesizer", 2)]);
        assert_eq!(report.turns, 10);
        assert!((report.cost_usd - 0.05).abs() < 1e-9);
        assert!((report.roles["synthesizer"].cost_usd - 0.01).abs() < 1e-9);

        // The trace, in the session's folder: the refused tap, the one that went through, the
        // step.
        let trace = SessionFolder::new(&handle.folder.path)
            .read_trace()
            .unwrap();
        let tools: Vec<&str> = trace
            .entries()
            .iter()
            .filter_map(|entry| match entry {
                Entry::Action(action) => Some(action.kind().tool()),
                _ => None,
            })
            .collect();
        assert_eq!(tools, ["tap", "tap"]);
        assert!(
            trace
                .entries()
                .iter()
                .any(|entry| matches!(entry, Entry::User { .. }))
        );

        // The agents: the Planner twice, the second time with the plan sent back; the Operator
        // on one conversation, resumed.
        let planner = agents.turns_of("planner");
        assert_eq!(planner.len(), 2);
        assert!(planner[1].prompt.contains("Say what the step taps"));
        let operator = agents.turns_of("operator");
        assert_eq!(operator.len(), 2);
        assert!(
            matches!(operator[1].conversation, Conversation::Resume(_)),
            "The Operator's second turn should resume its conversation"
        );
        assert!(operator[0].prompt.contains("qa@example.com"));
        assert_eq!(
            platform.log().last().map(String::as_str),
            Some("stopDriver")
        );
        assert!(engine.reply(&session, AuthoringReply::Save).await.is_err());
        assert_eq!(agents.issues.all(), Vec::<String>::new());
    })
    .await;
}

// Rejecting a recording

fn wrong_walk(client: Client, _: Issues) -> Pin<Box<dyn Future<Output = ()> + Send>> {
    // Refused on Continue, the agent taps the greeting instead and finishes.
    Box::pin(async move {
        client.call("observe", json!({})).await;
        client.call("tap", json!({"ref": "e3"})).await;
        client.call("tap", json!({"ref": "e2"})).await;
        client
            .call("mark_step", json!({"intent": "Tap Continue"}))
            .await;
        client
            .call("finish", json!({"summary": "Tapped the greeting"}))
            .await;
    })
}

fn ask_which(client: Client, _: Issues) -> Pin<Box<dyn Future<Output = ()> + Send>> {
    Box::pin(async move {
        client.call("observe", json!({})).await;
        client
            .call("ask_user", json!({"question": "Which button is Continue?"}))
            .await;
    })
}

#[tokio::test(flavor = "multi_thread")]
#[expect(clippy::too_many_lines, reason = "one session, step by step")]
async fn a_rejected_recording_starts_over_from_a_clean_launch() {
    within_a_minute(async {
        let plan = r#"{"intents":["Tap Continue"],"reusedFlows":["app.home"],"vars":[],"secrets":[],"openQuestions":[]}"#;
        // Rejected, it asks something unrelated, then asks to tap Continue and does once allowed.
        let agents = ScriptedAgents::new(
            &[plan],
            &[],
            vec![wrong_walk, ask_which, ask_to_continue, continue_and_finish],
        );
        let (engine, platform, project) =
            set_up(&agents, DANGEROUS_CONTINUE, ui_driver(&Arc::new(foreground()))).await;
        let handle = engine
            .start_authoring(&project, request("Tap Continue", Some("staging")))
            .await
            .unwrap();
        let session = handle.session;
        let mut log = follow(&engine, &session).await;
        log.until(AuthoringState::AwaitingPlanReview).await;
        engine
            .reply(&session, AuthoringReply::ApprovePlan)
            .await
            .unwrap();
        log.until(AuthoringState::AwaitingReview).await;
        let installs = || {
            platform
                .log()
                .iter()
                .filter(|call| call.starts_with("install"))
                .count()
        };
        let launches = installs();
        engine
            .reply(
                &session,
                AuthoringReply::RejectRecording {
                    feedback: "Tap Continue, not the text".to_owned(),
                },
            )
            .await
            .unwrap();

        // Relaunched, and the first walk's refusal isn't this question's to confirm.
        let asked = log.until(AuthoringState::NeedsInput).await;
        assert!(asked.events().contains(&SessionEvent::QuestionAsked {
            question: "Which button is Continue?".to_owned(),
            confirms: Vec::new(),
        }));
        assert_eq!(installs(), launches + 1);
        assert!(
            engine
                .reply(
                    &session,
                    AuthoringReply::Answer {
                        answer: "The second".to_owned(),
                        confirming: true
                    }
                )
                .await
                .is_err()
        );
        engine
            .reply(&session, AuthoringReply::answer("The second"))
            .await
            .unwrap();
        let allowed = log.until(AuthoringState::NeedsInput).await;
        assert!(allowed.events().contains(&SessionEvent::QuestionAsked {
            question: "May I tap Continue?".to_owned(),
            confirms: vec!["Continue".to_owned()],
        }));
        engine
            .reply(
                &session,
                AuthoringReply::Answer {
                    answer: "Yes".to_owned(),
                    confirming: true,
                },
            )
            .await
            .unwrap();
        log.until(AuthoringState::AwaitingReview).await;
        engine
            .reply(&session, AuthoringReply::ApproveRecording)
            .await
            .unwrap();
        log.until(AuthoringState::AwaitingSave).await;

        // `trace.json`, which the draft was written from, is the new walk's: the refused tap on
        // Continue and the allowed one, not the greeting the rejected walk tapped.
        let trace = SessionFolder::new(&handle.folder.path).read_trace().unwrap();
        let actions: Vec<_> = trace
            .entries()
            .iter()
            .filter_map(|entry| match entry {
                Entry::Action(action) => Some(action),
                _ => None,
            })
            .collect();
        let tools: Vec<&str> = actions.iter().map(|action| action.kind().tool()).collect();
        assert_eq!(tools, ["tap", "tap"]);
        assert!(actions.iter().all(|action| {
            action
                .target()
                .and_then(|target| target.fingerprint.identifier.as_deref())
                == Some("home.continue")
        }));
        assert!(agents.turns_of("operator")[1].prompt.contains("launched again"));
        engine.cancel(&session).await;
        assert_eq!(agents.issues.all(), Vec::<String>::new());
    })
    .await;
}

// Verifying

/// Approves the plan and the recording, and reads the log up to `state`.
async fn author_to_verification(
    engine: &Engine,
    project: &Project,
    state: AuthoringState,
) -> (SessionId, Read) {
    let handle = engine
        .start_authoring(project, request("Tap Continue", Some("staging")))
        .await
        .unwrap();
    let session = handle.session;
    let mut log = follow(engine, &session).await;
    let review = log.until(AuthoringState::AwaitingPlanReview).await;
    let plan = review.plans().last().cloned().unwrap();
    engine.reply(&session, answering(&plan)).await.unwrap();
    engine
        .reply(&session, AuthoringReply::ApprovePlan)
        .await
        .unwrap();
    log.until(AuthoringState::AwaitingReview).await;
    engine
        .reply(&session, AuthoringReply::ApproveRecording)
        .await
        .unwrap();
    (session, log.until(state).await)
}

#[tokio::test(flavor = "multi_thread")]
async fn the_draft_runs_as_many_times_as_the_project_says() {
    within_a_minute(async {
        let agents = walk_to_continue();
        let (engine, _, project) = set_up(
            &agents,
            "defaults: { verificationRuns: 2 }",
            ui_driver(&Arc::new(foreground())),
        )
        .await;
        let (session, verified) =
            author_to_verification(&engine, &project, AuthoringState::AwaitingSave).await;
        assert_eq!(verified.runs(), ["1 1/2 passed", "1 2/2 passed"]);
        engine.cancel(&session).await;
    })
    .await;
}

#[tokio::test(flavor = "multi_thread")]
async fn the_drafts_coverage_warnings_follow_it() {
    within_a_minute(async {
        // Continue isn't dangerous here, and the Operator proposes no check after tapping it (O9).
        let agents = walk_to_continue();
        let (engine, _, project) = set_up(
            &agents,
            "defaults: { verificationRuns: 1 }",
            ui_driver(&Arc::new(foreground())),
        )
        .await;
        let (session, verified) =
            author_to_verification(&engine, &project, AuthoringState::AwaitingSave).await;
        let events = verified.events();
        let synthesized = events
            .iter()
            .position(|event| matches!(event, SessionEvent::DraftSynthesized { .. }))
            .unwrap();
        let draft = verified.drafts().last().cloned().unwrap();
        let (flow, _) = Flow::read(&draft.text, None).unwrap();
        let last = flow.steps.last().unwrap().id.clone();
        assert_eq!(
            events[synthesized + 1],
            SessionEvent::Log {
                level: LogLevel::Warning,
                message: format!(
                    "The draft: Nothing is asserted after `{last}`, the last action: the flow \
                     passes whatever it did"
                ),
            }
        );
        engine.cancel(&session).await;
    })
    .await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_failed_run_ends_the_verification_and_reports_back() {
    within_a_minute(async {
        // The Operator's tap is the first; each run taps once, so the third tap is run 2's.
        let ui = FailingDriver {
            driver: foreground(),
            failing: 3,
            acted: Mutex::new(0),
        };
        let agents = walk_to_continue();
        let (engine, _, project) = set_up(
            &agents,
            "defaults: { verificationRuns: 3 }",
            ui_driver(&Arc::new(ui)),
        )
        .await;
        let (_, ended) = author_to_verification(&engine, &project, AuthoringState::Failed).await;

        // Run 3 never runs; with no other draft to try, the session fails with run 2's error.
        assert_eq!(ended.runs(), ["1 1/3 passed", "1 2/3 error"]);
        let Some(SessionEvent::AuthoringStateChanged {
            state: AuthoringState::Failed,
            error: Some(error),
        }) = ended.events().last().cloned()
        else {
            panic!("Expected a failure, got {:?}", ended.events().last());
        };
        assert_eq!(error.code, Code::XctestException);
        assert_eq!(error.message, "Run 2 of 3 failed: The tap threw");
    })
    .await;
}

// What the human reviews

#[tokio::test(flavor = "multi_thread")]
async fn the_screens_the_actions_left_and_the_passes_changes_are_logged() {
    within_a_minute(async {
        let agents = ScriptedAgents::new(&[&plan("Tap Continue")], &[REVIEW], vec![tap_and_finish]);
        let (engine, _, project) = set_up(
            &agents,
            "defaults: { verificationRuns: 1 }",
            ui_driver(&Arc::new(FramingDriver(foreground()))),
        )
        .await;
        let (session, verified) =
            author_to_verification(&engine, &project, AuthoringState::AwaitingSave).await;
        assert_eq!(verified.runs(), ["1 1/1 passed"]);
        engine.cancel(&session).await;
        let events: Vec<SessionEvent> = collect(engine.events(&session, 1).await)
            .await
            .into_iter()
            .map(|entry| entry.event)
            .collect();

        // The screen after the tap, right after it, in the session's artifacts.
        let tap = events
            .iter()
            .position(|event| matches!(event, SessionEvent::TraceAction { .. }))
            .unwrap();
        assert_eq!(
            events[tap + 1],
            SessionEvent::ArtifactCreated {
                path: "walk~screens/001.jpg".to_owned()
            }
        );
        let evidence = engine.evidence(&session).await.unwrap();
        let screen = evidence
            .files
            .iter()
            .find(|file| file.path == "walk~screens/001.jpg")
            .unwrap();
        assert_eq!(fs::read(&screen.file).unwrap(), JPEG);

        // The deterministic draft, then the pass's version of it, which verifies.
        let reviewed = events
            .iter()
            .position(|event| matches!(event, SessionEvent::DraftReviewed { .. }))
            .unwrap();
        let (
            SessionEvent::DraftReviewed { deterministic },
            SessionEvent::DraftSynthesized {
                attempt: 1,
                flow: polished,
            },
        ) = (&events[reviewed], &events[reviewed + 1])
        else {
            panic!("No review before the draft: {events:?}");
        };
        assert!(deterministic.text.contains("intent: Tap Continue"));
        assert!(!deterministic.text.contains("a1"));
        assert!(polished.text.contains("intent: Continue past the welcome"));
        assert!(polished.text.contains("id: a1"));
    })
    .await;
}

// Cancelling and refusals

#[tokio::test(flavor = "multi_thread")]
async fn cancelling_while_it_waits_ends_it_cancelled() {
    within_a_minute(async {
        let agents = ScriptedAgents::new(&[&plan("Tap Continue")], &[], Vec::new());
        let (engine, platform, project) = set_up(
            &agents,
            DANGEROUS_CONTINUE,
            ui_driver(&Arc::new(foreground())),
        )
        .await;
        let handle = engine
            .start_authoring(&project, request("Tap Continue", Some("staging")))
            .await
            .unwrap();
        let session = handle.session;
        let mut log = follow(&engine, &session).await;
        log.until(AuthoringState::AwaitingPlanReview).await;

        engine.cancel(&session).await;
        let ended = log.until_the_end().await;
        assert_eq!(
            ended.events().last(),
            Some(&SessionEvent::AuthoringStateChanged {
                state: AuthoringState::Cancelled,
                error: None
            })
        );
        // Nothing was prepared, so there's no driver to stop.
        assert!(platform.log().is_empty(), "{:?}", platform.log());
        assert!(
            engine
                .reply(&session, AuthoringReply::ApprovePlan)
                .await
                .is_err()
        );
        // An ended session replays from its folder.
        let replayed = collect(engine.events(&session, 1).await).await;
        assert_eq!(
            replayed.last().map(|entry| &entry.event),
            ended.events().last()
        );
    })
    .await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_planner_that_fails_fails_the_session() {
    within_a_minute(async {
        let agents = ScriptedAgents::new(&[r#"{"intents":[]}"#], &[], Vec::new());
        let (engine, _, project) = set_up(
            &agents,
            DANGEROUS_CONTINUE,
            ui_driver(&Arc::new(foreground())),
        )
        .await;
        let handle = engine
            .start_authoring(&project, request("Tap Continue", None))
            .await
            .unwrap();
        let entries = collect(engine.events(&handle.session, 1).await).await;
        let Some(SessionEvent::AuthoringStateChanged {
            state: AuthoringState::Failed,
            error: Some(error),
        }) = entries.last().map(|entry| entry.event.clone())
        else {
            panic!("Expected a failure, got {:?}", entries.last());
        };
        assert_eq!(error.code, Code::AgentOutputInvalid);
    })
    .await;
}

#[tokio::test(flavor = "multi_thread")]
async fn what_it_cant_start_with_is_refused_up_front() {
    let agents = ScriptedAgents::new(&[], &[], Vec::new());
    let (engine, _, project) = set_up(
        &agents,
        DANGEROUS_CONTINUE,
        ui_driver(&Arc::new(foreground())),
    )
    .await;
    for request in [
        request("  ", None),
        request("Tap", Some("prod")),
        AuthoringRequest {
            flow_id: Some(FlowId::new("app.home")),
            ..request("Tap", None)
        },
        AuthoringRequest {
            flow_id: Some(FlowId::new("not an id")),
            ..request("Tap", None)
        },
    ] {
        let error = engine
            .start_authoring(&project, request.clone())
            .await
            .unwrap_err();
        assert_eq!(error.code, Code::InvalidArguments, "{request:?}");
    }
}
