//! Authoring sessions on a fake platform with scripted agents:
//! every state from the intent to the saved flow, driven through `reply` as `crampet author`
//! drives it, and what the log, `trace.json` and the project's flows hold afterwards.

use crate::mcp::Client;
use crate::support;

use std::collections::{BTreeMap, HashMap, VecDeque};
use std::fs;
use std::future::Future;
use std::pin::Pin;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, SystemTime};

use async_trait::async_trait;
use crampet_agents::claude_code::{
    Content, Conversation, McpServerStatus, Session, Subtype, TerminalReason, Usage,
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
use crampet_engine::{AuthoringHandle, AuthoringReply, AuthoringRequest, Engine, EventStream};

use crampet_flows::Flow;
use crampet_persistence::SessionFolder;
use crampet_primitives::error::Code;
use crampet_primitives::{CrampetError, FlowId, Role, Size};
use crampet_projects::Project;
use serde_json::json;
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

const JPEG: [u8; 4] = [0xFF, 0xD8, 0xFF, 0xD9];

/// The welcome screen, always in the foreground.
struct WelcomeDriver {
    driver: ScriptedDriver,
    /// The action that throws, as a tap the driver can't do would, counted from 1.
    failing_action: Option<usize>,
    actions: AtomicUsize,
    takes_pictures: bool,
}

fn welcome() -> WelcomeDriver {
    WelcomeDriver {
        driver: ScriptedDriver::new(vec![screen()]),
        failing_action: None,
        actions: AtomicUsize::new(0),
        takes_pictures: false,
    }
}

fn ui(driver: WelcomeDriver) -> Arc<dyn crampet_device::UiDriver> {
    ui_driver(&Arc::new(driver))
}

#[async_trait]
impl ScreenOnlyDriver for WelcomeDriver {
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
        if Some(self.actions.fetch_add(1, Ordering::SeqCst) + 1) == self.failing_action {
            return Err(CrampetError::new(Code::XctestException, "The tap threw"));
        }
        self.driver.act(action, target, app_id, timeout).await
    }

    async fn screen_frame(&self, _: f64) -> Result<DeviceFrame, CrampetError> {
        if !self.takes_pictures {
            return Err(CrampetError::new(Code::Unsupported, "No pictures"));
        }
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

// The project and its session

const DANGEROUS_CONTINUE: &str = "dangerousLabels: [Continue]";
const ONE_RUN: &str = "defaults: { verificationRuns: 1 }";

/// A project on the welcome screen, its last lines of `crampet.yaml` `config`.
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

fn request(intent: &str, environment: Option<&str>) -> AuthoringRequest {
    AuthoringRequest {
        environment: environment.map(str::to_owned),
        device: Some(sim_1()),
        ..AuthoringRequest::new(intent)
    }
}

/// A started session and its log, read a state at a time.
struct Authoring {
    engine: Engine,
    platform: FakePlatform,
    project: Project,
    handle: AuthoringHandle,
    stream: EventStream,
    /// Everything read so far.
    log: Vec<SessionEntry>,
}

impl Authoring {
    async fn start(
        agents: &ScriptedAgents,
        config: &str,
        driver: WelcomeDriver,
        request: AuthoringRequest,
    ) -> Self {
        let (engine, platform, project) = set_up(agents, config, ui(driver)).await;
        let handle = engine.start_authoring(&project, request).await.unwrap();
        let stream = engine.events(&handle.session, 1).await;
        Self {
            engine,
            platform,
            project,
            handle,
            stream,
            log: Vec::new(),
        }
    }

    async fn reply(&self, reply: AuthoringReply) -> Result<(), CrampetError> {
        self.engine.reply(&self.handle.session, reply).await
    }

    async fn cancel(&self) {
        self.engine.cancel(&self.handle.session).await;
    }

    /// The events up to the one that moves the session to `state`, that one included.
    async fn until(&mut self, state: AuthoringState) -> Vec<SessionEvent> {
        let mut events = Vec::new();
        while let Some(entry) = self.stream.next().await {
            let entry = entry.unwrap();
            events.push(entry.event.clone());
            self.log.push(entry);
            if let Some(SessionEvent::AuthoringStateChanged {
                state: reached,
                error,
            }) = events.last()
            {
                if *reached == state {
                    return events;
                }
                assert!(
                    !reached.is_terminal(),
                    "Ended {reached:?} before {state:?}: {error:?}"
                );
            }
        }
        panic!("The stream ended before {state:?}");
    }

    async fn until_the_end(&mut self) -> Vec<SessionEvent> {
        let mut events = Vec::new();
        while let Some(entry) = self.stream.next().await {
            let entry = entry.unwrap();
            events.push(entry.event.clone());
            self.log.push(entry);
        }
        events
    }

    /// Approves the plan and the recording, and reads the log up to `state`.
    async fn approve_up_to(&mut self, state: AuthoringState) -> Vec<SessionEvent> {
        let proposed = self.until(AuthoringState::AwaitingPlanReview).await;
        let plan = plans(&proposed).pop().unwrap();
        self.reply(answering(&plan)).await.unwrap();
        self.reply(AuthoringReply::ApprovePlan).await.unwrap();
        self.until(AuthoringState::AwaitingReview).await;
        self.reply(AuthoringReply::ApproveRecording).await.unwrap();
        self.until(state).await
    }

    fn trace(&self) -> Vec<Entry> {
        SessionFolder::new(&self.handle.folder.path)
            .read_trace()
            .unwrap()
            .entries()
            .to_vec()
    }
}

fn plans(events: &[SessionEvent]) -> Vec<PlanRecord> {
    events
        .iter()
        .filter_map(|event| match event {
            SessionEvent::PlanProposed { plan } | SessionEvent::PlanEdited { plan } => {
                Some(plan.clone())
            }
            _ => None,
        })
        .collect()
}

fn last_draft(events: &[SessionEvent]) -> FlowText {
    events
        .iter()
        .rev()
        .find_map(|event| match event {
            SessionEvent::DraftSynthesized { flow, .. } => Some(flow.clone()),
            _ => None,
        })
        .unwrap()
}

/// Each verification run as `<attempt> <run>/<runs> <status>`.
fn runs(events: &[SessionEvent]) -> Vec<String> {
    events
        .iter()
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

fn failure(events: &[SessionEvent]) -> &CrampetError {
    let Some(SessionEvent::AuthoringStateChanged {
        state: AuthoringState::Failed,
        error: Some(error),
    }) = events.last()
    else {
        panic!("Expected a failure, got {:?}", events.last());
    };
    error
}

fn ended(state: AuthoringState) -> SessionEvent {
    SessionEvent::AuthoringStateChanged { state, error: None }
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

/// Sends the plan back once, then answers its question and approves it.
async fn review_the_plan(session: &mut Authoring) {
    let proposed = session.until(AuthoringState::AwaitingPlanReview).await;
    assert_eq!(plans(&proposed).len(), 1);
    // Its question is still open.
    assert!(session.reply(AuthoringReply::ApprovePlan).await.is_err());
    let feedback = "Say what the step taps".to_owned();
    session
        .reply(AuthoringReply::RevisePlan { feedback })
        .await
        .unwrap();
    let revised = session.until(AuthoringState::AwaitingPlanReview).await;
    let plan = plans(&revised).pop().unwrap();
    assert_eq!(plan.intents, ["Tap Continue"]);
    session.reply(answering(&plan)).await.unwrap();
    session.reply(AuthoringReply::ApprovePlan).await.unwrap();
}

/// The Operator is refused the dangerous tap and asks; the answer allows it once.
async fn allow_the_tap_and_approve_the_recording(session: &mut Authoring) {
    let asked = session.until(AuthoringState::NeedsInput).await;
    assert!(asked.contains(&SessionEvent::QuestionAsked {
        question: "May I tap Continue?".to_owned(),
        confirms: vec!["Continue".to_owned()],
    }));
    session
        .reply(AuthoringReply::Answer {
            answer: "Yes, go ahead".to_owned(),
            confirming: true,
        })
        .await
        .unwrap();
    let recorded = session.until(AuthoringState::AwaitingReview).await;
    assert!(recorded.contains(&SessionEvent::ExplorationFinished {
        summary: "Home greets the user".to_owned(),
        assertions: vec!["The greeting shows".to_owned()],
    }));
    session
        .reply(AuthoringReply::ApproveRecording)
        .await
        .unwrap();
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

/// The whole log, in order, by kind.
fn assert_the_log_kinds(log: &[SessionEntry]) {
    let planned = "authoringStarted, state planning, agentStarted, agentSpent, planProposed, \
         state awaitingPlanReview, planRevisionRequested, state planning, agentStarted, \
         agentSpent, planProposed, state awaitingPlanReview, planEdited, planApproved";
    let explored = "state preparing, artifactCreated, state exploring, agentStarted, agentSaid, \
         agentSpent, traceAction, questionAsked, state needsInput, questionAnswered, \
         state exploring, agentStarted, agentSaid, agentSpent, traceAction, traceStepMarked, \
         traceFinished, explorationFinished, state awaitingReview, recordingApproved";
    let drafted = "state synthesizing, agentStarted, agentSpent, log, draftSynthesized, \
         state verifying";
    let run = "artifactCreated, artifactCreated, artifactCreated, draftVerified";
    let saved = "state awaitingSave, flowSaved, state done";
    let expected = [planned, explored, drafted, run, run, run, saved].join(", ");
    let kinds: Vec<String> = log.iter().map(|entry| kind(&entry.event)).collect();
    assert_eq!(kinds.join(", "), expected);
}

/// Every role's model and spend, as the eval report reads them from the log.
fn assert_the_report_reads_the_spend(log: &[SessionEntry]) {
    let intent = EvalIntent {
        id: "continue".to_owned(),
        intent: "Tap Continue".to_owned(),
        launch_arguments: Vec::new(),
    };
    let report = IntentReport::from_entries(&intent, log);
    let roles = ["operator", "planner", "synthesizer"];
    assert_eq!(report.models.keys().collect::<Vec<_>>(), roles);
    // Two calls each but the Synthesiser pass's one, 2 turns and $0.01 a call.
    let turns: Vec<i64> = report.roles.values().map(|spend| spend.turns).collect();
    assert_eq!(turns, [4, 4, 2]);
    assert!((report.cost_usd - 0.05).abs() < 1e-9);
}

/// The trace holds the refused tap, the one that went through and the step; the Planner is asked
/// again with the feedback; the Operator goes on in one conversation.
fn assert_the_trace_and_the_agents(session: &Authoring, agents: &ScriptedAgents) {
    let trace = session.trace();
    let tools: Vec<&str> = trace
        .iter()
        .filter_map(|entry| match entry {
            Entry::Action(action) => Some(action.kind().tool()),
            _ => None,
        })
        .collect();
    assert_eq!(tools, ["tap", "tap"]);
    assert!(
        trace
            .iter()
            .any(|entry| matches!(entry, Entry::User { .. }))
    );

    let planner = agents.turns_of("planner");
    assert_eq!(planner.len(), 2);
    assert!(planner[1].prompt.contains("Say what the step taps"));
    let operator = agents.turns_of("operator");
    assert_eq!(operator.len(), 2);
    assert!(matches!(operator[1].conversation, Conversation::Resume(_)));
    assert!(operator[0].prompt.contains("qa@example.com"));
}

#[tokio::test(flavor = "multi_thread")]
async fn a_session_goes_from_the_intent_to_a_saved_flow() {
    within_a_minute(async {
        // Given a project where Continue is dangerous, and agents that plan, ask and record
        let agents = ScriptedAgents::new(
            &[&plan("Continue past the welcome"), &plan("Tap Continue")],
            &[],
            vec![ask_to_continue, continue_and_finish],
        );
        let request = AuthoringRequest {
            launch_arguments: vec!["-skipLogin".to_owned()],
            ..request("Continue past the welcome", Some("staging"))
        };
        let mut session = Authoring::start(&agents, DANGEROUS_CONTINUE, welcome(), request).await;

        // When the human reviews the plan, the question, the recording and the draft
        review_the_plan(&mut session).await;
        allow_the_tap_and_approve_the_recording(&mut session).await;
        let verified = session.until(AuthoringState::AwaitingSave).await;
        session.reply(AuthoringReply::Save).await.unwrap();
        let done = session.until_the_end().await;

        // Then the verified draft is saved under the id made from the intent
        let flow_id = session.handle.flow_id.clone();
        assert_eq!(flow_id.as_str(), "authored.continue-past-the-welcome");
        let draft = last_draft(&verified);
        assert_eq!(draft.id, flow_id);
        assert!(draft.text.contains("ref: app.home"), "{}", draft.text);
        assert!(draft.text.contains("home.continue"), "{}", draft.text);
        // Golden takes `defaults.verificationRuns` (3) clean runs in a row.
        assert_eq!(
            runs(&verified),
            ["1 1/3 passed", "1 2/3 passed", "1 3/3 passed"]
        );
        // The Synthesiser pass's answer isn't a patch: the deterministic draft is kept.
        assert!(verified.iter().any(|event| matches!(
            event,
            SessionEvent::Log { level: LogLevel::Warning, message }
                if message.contains("Synthesiser pass")
        )));
        assert_eq!(done.last(), Some(&ended(AuthoringState::Done)));
        let path = done
            .iter()
            .find_map(|event| match event {
                SessionEvent::FlowSaved { path, .. } => Some(path),
                _ => None,
            })
            .unwrap();
        let file = session.project.root.join(".crampet/flows").join(path);
        assert_eq!(fs::read_to_string(file).unwrap(), draft.text);

        // Then the log, the trace and the agents' turns tell the whole session
        assert_the_log_kinds(&session.log);
        assert_the_report_reads_the_spend(&session.log);
        assert_the_trace_and_the_agents(&session, &agents);
        assert_eq!(
            session.platform.log().last().map(String::as_str),
            Some("stopDriver")
        );
        assert!(session.reply(AuthoringReply::Save).await.is_err());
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

fn installs(platform: &FakePlatform) -> usize {
    let log = platform.log();
    log.iter()
        .filter(|call| call.starts_with("install"))
        .count()
}

/// Answers the unrelated question, which can't confirm anything, then allows the tap.
async fn answer_then_allow(session: &mut Authoring) {
    let confirming = AuthoringReply::Answer {
        answer: "The second".to_owned(),
        confirming: true,
    };
    assert!(session.reply(confirming).await.is_err());
    session
        .reply(AuthoringReply::answer("The second"))
        .await
        .unwrap();
    let allowed = session.until(AuthoringState::NeedsInput).await;
    assert!(allowed.contains(&SessionEvent::QuestionAsked {
        question: "May I tap Continue?".to_owned(),
        confirms: vec!["Continue".to_owned()],
    }));
    session.reply(AuthoringReply::allow_once()).await.unwrap();
}

#[tokio::test(flavor = "multi_thread")]
async fn a_rejected_recording_starts_over_from_a_clean_launch() {
    within_a_minute(async {
        // Given a recording that tapped the wrong element after being refused Continue
        let agents = ScriptedAgents::new(
            &[&plan("Tap Continue")],
            &[],
            vec![wrong_walk, ask_which, ask_to_continue, continue_and_finish],
        );
        let request = request("Tap Continue", Some("staging"));
        let mut session = Authoring::start(&agents, DANGEROUS_CONTINUE, welcome(), request).await;
        let proposed = session.until(AuthoringState::AwaitingPlanReview).await;
        let approved = plans(&proposed).pop().unwrap();
        session.reply(answering(&approved)).await.unwrap();
        session.reply(AuthoringReply::ApprovePlan).await.unwrap();
        session.until(AuthoringState::AwaitingReview).await;
        let launches = installs(&session.platform);

        // When the human rejects it
        let feedback = "Tap Continue, not the text".to_owned();
        session
            .reply(AuthoringReply::RejectRecording { feedback })
            .await
            .unwrap();

        // Then the app is launched again, and the first walk's refusal can't be confirmed
        let asked = session.until(AuthoringState::NeedsInput).await;
        assert!(asked.contains(&SessionEvent::QuestionAsked {
            question: "Which button is Continue?".to_owned(),
            confirms: Vec::new(),
        }));
        assert_eq!(installs(&session.platform), launches + 1);
        answer_then_allow(&mut session).await;

        // Then `trace.json`, which the draft is written from, holds only the new walk
        session.until(AuthoringState::AwaitingReview).await;
        let tapped: Vec<Option<String>> = session
            .trace()
            .iter()
            .filter_map(|entry| match entry {
                Entry::Action(action) => Some(action.target()?.fingerprint.identifier.clone()),
                _ => None,
            })
            .collect();
        assert_eq!(tapped, vec![Some("home.continue".to_owned()); 2]);
        assert!(
            agents.turns_of("operator")[1]
                .prompt
                .contains("launched again")
        );
        session.cancel().await;
        assert_eq!(agents.issues.all(), Vec::<String>::new());
    })
    .await;
}

// Verifying

#[tokio::test(flavor = "multi_thread")]
async fn a_draft_with_no_check_after_its_last_action_is_followed_by_a_warning() {
    within_a_minute(async {
        // Given a walk that proposes no check after its tap (O9)
        let agents = walk_to_continue();
        let request = request("Tap Continue", Some("staging"));
        let mut session = Authoring::start(&agents, ONE_RUN, welcome(), request).await;

        // When it is drafted
        let events = session.approve_up_to(AuthoringState::AwaitingSave).await;

        // Then the warning is logged right after the draft
        let synthesized = events
            .iter()
            .position(|event| matches!(event, SessionEvent::DraftSynthesized { .. }))
            .unwrap();
        let (flow, _) = Flow::read(&last_draft(&events).text, None).unwrap();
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
        session.cancel().await;
    })
    .await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_failed_run_ends_the_verification_and_fails_the_session() {
    within_a_minute(async {
        // Given a tap that throws the third time: the Operator's is first, then one per run
        let driver = WelcomeDriver {
            failing_action: Some(3),
            ..welcome()
        };
        let agents = walk_to_continue();
        let request = request("Tap Continue", Some("staging"));
        let mut session = Authoring::start(
            &agents,
            "defaults: { verificationRuns: 3 }",
            driver,
            request,
        )
        .await;

        // When the draft is verified
        let events = session.approve_up_to(AuthoringState::Failed).await;

        // Then run 3 never runs, and with no other draft the session fails with run 2's error
        assert_eq!(runs(&events), ["1 1/3 passed", "1 2/3 error"]);
        let error = failure(&events);
        assert_eq!(error.code, Code::XctestException);
        assert_eq!(error.message, "Run 2 of 3 failed: The tap threw");
    })
    .await;
}

// What the human reviews

#[tokio::test(flavor = "multi_thread")]
async fn the_screens_the_actions_left_and_the_passes_changes_are_logged() {
    within_a_minute(async {
        // Given a driver that takes pictures, and a Synthesiser pass that edits the draft
        let driver = WelcomeDriver {
            takes_pictures: true,
            ..welcome()
        };
        let agents = ScriptedAgents::new(&[&plan("Tap Continue")], &[REVIEW], vec![tap_and_finish]);
        let request = request("Tap Continue", Some("staging"));
        let mut session = Authoring::start(&agents, ONE_RUN, driver, request).await;

        // When it is authored up to the save
        let verified = session.approve_up_to(AuthoringState::AwaitingSave).await;
        assert_eq!(runs(&verified), ["1 1/1 passed"]);
        session.cancel().await;
        let events: Vec<SessionEvent> = session.log.iter().map(|e| e.event.clone()).collect();

        // Then the screen after the tap follows it, in the session's artifacts
        let tap = events
            .iter()
            .position(|event| matches!(event, SessionEvent::TraceAction { .. }))
            .unwrap();
        let path = "walk~screens/001.jpg".to_owned();
        assert_eq!(events[tap + 1], SessionEvent::ArtifactCreated { path });
        let evidence = session
            .engine
            .evidence(&session.handle.session)
            .await
            .unwrap();
        let screen = evidence
            .files
            .iter()
            .find(|file| file.path == "walk~screens/001.jpg")
            .unwrap();
        assert_eq!(fs::read(&screen.file).unwrap(), JPEG);

        // Then the deterministic draft is logged before the pass's version of it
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
        // Given a session waiting for its plan's review
        let agents = ScriptedAgents::new(&[&plan("Tap Continue")], &[], Vec::new());
        let request = request("Tap Continue", Some("staging"));
        let mut session = Authoring::start(&agents, DANGEROUS_CONTINUE, welcome(), request).await;
        session.until(AuthoringState::AwaitingPlanReview).await;

        // When it is cancelled
        session.cancel().await;

        // Then it ends cancelled, takes no reply and replays from its folder
        let events = session.until_the_end().await;
        assert_eq!(events.last(), Some(&ended(AuthoringState::Cancelled)));
        // Nothing was prepared, so there's no driver to stop.
        assert!(
            session.platform.log().is_empty(),
            "{:?}",
            session.platform.log()
        );
        assert!(session.reply(AuthoringReply::ApprovePlan).await.is_err());
        let replayed = collect(session.engine.events(&session.handle.session, 1).await).await;
        assert_eq!(replayed.last().map(|entry| &entry.event), events.last());
    })
    .await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_planner_that_fails_fails_the_session() {
    within_a_minute(async {
        // Given a Planner that answers with no intent
        let agents = ScriptedAgents::new(&[r#"{"intents":[]}"#], &[], Vec::new());
        let request = request("Tap Continue", None);
        let mut session = Authoring::start(&agents, DANGEROUS_CONTINUE, welcome(), request).await;

        // When the session runs
        let events = session.until_the_end().await;

        // Then it fails with the agent's output
        assert_eq!(failure(&events).code, Code::AgentOutputInvalid);
    })
    .await;
}

#[tokio::test(flavor = "multi_thread")]
async fn what_it_cant_start_with_is_refused_up_front() {
    // Given a project with one flow, `app.home`
    let agents = ScriptedAgents::new(&[], &[], Vec::new());
    let (engine, _, project) = set_up(&agents, DANGEROUS_CONTINUE, ui(welcome())).await;
    let with_id = |id: &str| AuthoringRequest {
        flow_id: Some(FlowId::new(id)),
        ..request("Tap", None)
    };

    for (name, request) in [
        ("blank intent", request("  ", None)),
        ("unknown environment", request("Tap", Some("prod"))),
        ("taken flow id", with_id("app.home")),
        ("malformed flow id", with_id("not an id")),
    ] {
        // When it starts
        let error = engine.start_authoring(&project, request).await.unwrap_err();

        // Then it is refused as invalid arguments
        assert_eq!(error.code, Code::InvalidArguments, "{name}");
    }
}
