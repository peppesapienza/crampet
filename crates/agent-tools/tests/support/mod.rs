//! What the agent tools' tests share: Swift's `Tests/AgentToolsTests/Support` (an MCP client,
//! `NavigationDriver`, `TracedTools`) and `FillSecretTests`' sign-in fakes, which the trace tests
//! use too.
#![allow(dead_code)] // Each test binary uses its own part.

use std::collections::HashMap;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, SystemTime};

use async_trait::async_trait;
use crampet_agent_tools::{
    AgentToolServer, AppRelauncher, DeviceTools, DeviceToolsOptions, SecretScope, ToolBudget,
    ToolEndpoint, ToolOutput, TraceRecorder,
};
use crampet_device::trace::{Action, Entry};
use crampet_device::{
    ActionOutcome, AlertAction, AppState, DeviceAlert, DeviceButton, DeviceFrame, DeviceSession,
    ElementAction, ElementNode, ElementTarget, Method, Snapshot,
};
use crampet_device_test_support::{Element, ScreenOnlyDriver, app, session, stacking, ui_driver};
use crampet_primitives::error::Code;
use crampet_primitives::{CrampetError, Point, Role, Size};
use crampet_projects::SecretProvider;
use serde_json::{Value, json};

pub fn lock<T>(mutex: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

// MARK: - An MCP client

/// A minimal MCP client over HTTP, as the Swift SDK's `Client` with `HTTPClientTransport`
/// (streaming off) talks to the server: JSON-RPC POSTs with the bearer token.
#[derive(Debug)]
pub struct Client {
    http: reqwest::Client,
    url: String,
    token: String,
    next_id: AtomicU64,
}

/// A `tools/call` result.
#[derive(Debug, Clone)]
pub struct CallResult {
    pub content: Vec<Value>,
    pub is_error: Option<bool>,
}

impl CallResult {
    /// The text contents, one per line.
    pub fn text(&self) -> String {
        self.content
            .iter()
            .filter(|content| content["type"] == "text")
            .filter_map(|content| content["text"].as_str())
            .collect::<Vec<_>>()
            .join("\n")
    }

    /// The base64 data of the images, with their MIME types.
    pub fn images(&self) -> Vec<(String, String)> {
        self.content
            .iter()
            .filter(|content| content["type"] == "image")
            .map(|content| {
                (
                    content["data"].as_str().unwrap_or_default().to_owned(),
                    content["mimeType"].as_str().unwrap_or_default().to_owned(),
                )
            })
            .collect()
    }

    /// `isError == true`.
    pub fn is_error(&self) -> bool {
        self.is_error == Some(true)
    }
}

pub const PROTOCOL_VERSION: &str = "2025-06-18";

impl Client {
    /// Initialized against `endpoint` with its bearer token.
    pub async fn connected(endpoint: &ToolEndpoint) -> Client {
        let client = Client {
            http: reqwest::Client::new(),
            url: endpoint.url.clone(),
            token: endpoint.token.clone(),
            next_id: AtomicU64::new(1),
        };
        let initialized = client
            .request(
                "initialize",
                json!({"protocolVersion": PROTOCOL_VERSION, "capabilities": {},
                       "clientInfo": {"name": "test", "version": "1"}}),
            )
            .await;
        assert!(initialized.get("result").is_some(), "{initialized}");
        let (status, _) = client
            .post(&json!({"jsonrpc": "2.0", "method": "notifications/initialized"}))
            .await;
        assert!((200..300).contains(&status), "initialized: {status}");
        client
    }

    pub async fn post(&self, message: &Value) -> (u16, Value) {
        let response = self
            .http
            .post(&self.url)
            .header("Authorization", format!("Bearer {}", self.token))
            .header("Content-Type", "application/json")
            .header("Accept", "application/json, text/event-stream")
            .header("MCP-Protocol-Version", PROTOCOL_VERSION)
            .body(message.to_string())
            .send()
            .await
            .unwrap();
        let status = response.status().as_u16();
        let body = response.bytes().await.unwrap();
        let value = serde_json::from_slice(&body).unwrap_or(Value::Null);
        (status, value)
    }

    /// The JSON-RPC response to `method` with `params`.
    pub async fn request(&self, method: &str, params: Value) -> Value {
        let id = self.next_id.fetch_add(1, Ordering::Relaxed);
        let (status, response) = self
            .post(&json!({"jsonrpc": "2.0", "id": id, "method": method, "params": params}))
            .await;
        assert_eq!(status, 200, "{method}: {response}");
        response
    }

    /// The tools listed, as their JSON.
    pub async fn list_tools(&self) -> Vec<Value> {
        let response = self.request("tools/list", json!({})).await;
        response["result"]["tools"].as_array().unwrap().clone()
    }

    pub async fn tool_names(&self) -> Vec<String> {
        self.list_tools()
            .await
            .iter()
            .map(|tool| tool["name"].as_str().unwrap().to_owned())
            .collect()
    }

    pub async fn call_tool(&self, name: &str, arguments: Value) -> CallResult {
        let response = self
            .request("tools/call", json!({"name": name, "arguments": arguments}))
            .await;
        let result = &response["result"];
        assert!(result.is_object(), "{name}: {response}");
        CallResult {
            content: result["content"].as_array().unwrap().clone(),
            is_error: result["isError"].as_bool(),
        }
    }
}

/// POSTs an `initialize` request to `url` and returns the status code.
pub async fn post_initialize(url: &str, token: Option<&str>) -> u16 {
    let mut request = reqwest::Client::new()
        .post(url)
        .header("Content-Type", "application/json")
        .header("Accept", "application/json, text/event-stream")
        .body(
            json!({"jsonrpc": "2.0", "id": 1, "method": "initialize",
                   "params": {"protocolVersion": PROTOCOL_VERSION, "capabilities": {},
                              "clientInfo": {"name": "test", "version": "1"}}})
            .to_string(),
        );
    if let Some(token) = token {
        request = request.header("Authorization", format!("Bearer {token}"));
    }
    request.send().await.unwrap().status().as_u16()
}

/// Serves `tools`' tools on a new server: the client, and the server to stop.
pub async fn serve(
    tools: &DeviceTools,
    budget: Option<Arc<ToolBudget>>,
) -> (Client, AgentToolServer) {
    let server = AgentToolServer::default();
    let endpoint = server
        .open_session(tools.tools().unwrap(), tools.scope().clone(), budget)
        .await
        .unwrap();
    (Client::connected(&endpoint).await, server)
}

// MARK: - NavigationDriver

type Screen = Box<dyn Fn(u64) -> Snapshot + Send + Sync>;

/// A fake `UIDriver` for the navigation tools: shows `screens` in turn, moving to the next on
/// every action, swipe, alert answer or back press (or on every snapshot, with
/// `advancing_on_snapshot`), and records what it was asked. `failing_first_action` refuses the
/// first with `TARGET_NOT_FOUND`.
pub struct NavigationDriver {
    screens: Vec<Screen>,
    advances_on_snapshot: bool,
    has_hardware_back: bool,
    state: Mutex<NavigationState>,
}

#[derive(Default)]
struct NavigationState {
    screen: usize,
    fails_next: bool,
    calls: Vec<String>,
    swipes: Vec<(Point, Point)>,
}

impl NavigationDriver {
    pub fn new(screens: Vec<Vec<Element>>) -> Self {
        Self::scripted(screens, false, false, false)
    }

    pub fn scripted(
        screens: Vec<Vec<Element>>,
        advancing_on_snapshot: bool,
        has_hardware_back: bool,
        failing_first_action: bool,
    ) -> Self {
        Self {
            screens: screens
                .into_iter()
                .map(|elements| {
                    Box::new(move |generation| stacking(&elements, &[], generation)) as Screen
                })
                .collect(),
            advances_on_snapshot: advancing_on_snapshot,
            has_hardware_back,
            state: Mutex::new(NavigationState {
                fails_next: failing_first_action,
                ..NavigationState::default()
            }),
        }
    }

    /// Screens with nested elements, as the children of the application.
    pub fn trees(trees: Vec<Vec<ElementNode>>) -> Self {
        Self {
            screens: trees
                .into_iter()
                .map(|children| {
                    Box::new(move |generation| app(children.clone(), Vec::new(), generation))
                        as Screen
                })
                .collect(),
            advances_on_snapshot: false,
            has_hardware_back: false,
            state: Mutex::default(),
        }
    }

    pub fn alert() -> DeviceAlert {
        DeviceAlert {
            title: Some("Allow?".into()),
            message: None,
            buttons: vec!["Don't Allow".into(), "Allow".into()],
        }
    }

    pub fn calls(&self) -> Vec<String> {
        lock(&self.state).calls.clone()
    }

    pub fn swipes(&self) -> Vec<(Point, Point)> {
        lock(&self.state).swipes.clone()
    }

    fn record(&self, call: String, advancing: bool) {
        let mut state = lock(&self.state);
        state.calls.push(call);
        if advancing {
            state.screen += 1;
        }
    }
}

/// An action as Swift prints the enum case: `tap`, `longPress(0.7 seconds)`.
pub fn swift_action(action: &ElementAction) -> String {
    match action {
        ElementAction::LongPress(duration) => {
            format!("longPress({} seconds)", duration.as_secs_f64())
        }
        action => crampet_device_test_support::action_verb(action),
    }
}

fn button_name(button: DeviceButton) -> &'static str {
    match button {
        DeviceButton::Home => "home",
        DeviceButton::Back => "back",
    }
}

fn swift_alert_action(action: &AlertAction) -> String {
    match action {
        AlertAction::Accept => "accept".into(),
        AlertAction::Dismiss => "dismiss".into(),
        AlertAction::TapButton(label) => format!("tapButton({label:?})"),
    }
}

#[async_trait]
impl ScreenOnlyDriver for NavigationDriver {
    async fn snapshot(
        &self,
        _app_id: &str,
        generation: u64,
        _including_system_surfaces: bool,
    ) -> Result<Snapshot, CrampetError> {
        let screen = {
            let mut state = lock(&self.state);
            let screen = state.screen.min(self.screens.len() - 1);
            if self.advances_on_snapshot {
                state.screen += 1;
            }
            screen
        };
        Ok((self.screens[screen])(generation))
    }

    async fn app_state(&self, _app_id: &str) -> Result<AppState, CrampetError> {
        Ok(AppState::Foreground)
    }

    async fn act(
        &self,
        action: &ElementAction,
        target: &ElementTarget,
        _app_id: &str,
        _timeout: Duration,
    ) -> Result<ActionOutcome, CrampetError> {
        let ElementTarget::Element {
            query,
            expected_frame,
        } = target
        else {
            return Err(CrampetError::new(Code::Internal, "Only element targets"));
        };
        let fails = std::mem::take(&mut lock(&self.state).fails_next);
        // As the driver words it, quoting the app's label.
        if fails {
            return Err(CrampetError::new(
                Code::TargetNotFound,
                format!("No element matches {query}"),
            ));
        }
        self.record(format!("{} {query}", swift_action(action)), true);
        Ok(ActionOutcome {
            method: Method::Element,
            resolved_frame: *expected_frame,
            matches: 1,
        })
    }

    async fn swipe(
        &self,
        start: Point,
        end: Point,
        _duration: Duration,
    ) -> Result<(), CrampetError> {
        lock(&self.state).swipes.push((start, end));
        self.record("swipe".into(), true);
        Ok(())
    }

    async fn alert(
        &self,
        _app_id: &str,
        _timeout: Duration,
    ) -> Result<Option<DeviceAlert>, CrampetError> {
        Ok(Some(Self::alert()))
    }

    async fn handle_alert(
        &self,
        action: &AlertAction,
        _app_id: &str,
        _timeout: Duration,
    ) -> Result<DeviceAlert, CrampetError> {
        self.record(format!("alert {}", swift_alert_action(action)), true);
        Ok(Self::alert())
    }

    async fn press_button(&self, button: DeviceButton) -> Result<(), CrampetError> {
        if !self.has_hardware_back || button != DeviceButton::Back {
            return Err(CrampetError::new(
                Code::Unsupported,
                format!("No {} button", button_name(button)),
            ));
        }
        self.record(format!("press {}", button_name(button)), true);
        Ok(())
    }

    async fn screen_frame(&self, scale: f64) -> Result<DeviceFrame, CrampetError> {
        self.record(format!("screenshot {scale}"), false);
        Ok(DeviceFrame {
            jpeg: vec![0xFF, 0xD8, 0xFF, 0xD9],
            size: Size::new(200.0, 400.0),
            captured_at: SystemTime::now(),
        })
    }
}

// MARK: - TracedTools

/// `DeviceTools` recording a trace, called directly as `crampet device` does: the trace is the
/// recorder's, so no MCP server is needed to check it.
pub struct TracedTools {
    pub tools: DeviceTools,
    pub recorder: Arc<TraceRecorder>,
}

#[derive(Default)]
pub struct TracedOptions {
    pub relauncher: Option<Arc<dyn AppRelauncher>>,
    pub secrets: Option<Arc<dyn SecretProvider>>,
    pub dangerous_labels: crampet_agent_tools::DangerousLabels,
}

impl TracedTools {
    pub fn new<T: ScreenOnlyDriver>(driver: &Arc<T>) -> Self {
        Self::with(driver, TracedOptions::default())
    }

    pub fn with<T: ScreenOnlyDriver>(driver: &Arc<T>, options: TracedOptions) -> Self {
        let scope = SecretScope::default();
        let recorder = Arc::new(TraceRecorder::new(scope.clone()));
        let tools = DeviceTools::with_options(
            Arc::new(session(ui_driver(driver), Duration::from_millis(100))),
            DeviceToolsOptions {
                relauncher: options.relauncher,
                secrets: options.secrets,
                scope,
                recorder: Some(recorder.clone()),
                dangerous_labels: options.dangerous_labels,
            },
        );
        Self { tools, recorder }
    }

    /// Calls the tool `name` with `arguments`, a JSON object as text.
    pub async fn call(&self, name: &str, arguments: &str) -> ToolOutput {
        let tool = self
            .tools
            .tools()
            .unwrap()
            .into_iter()
            .find(|tool| tool.name == name)
            .unwrap_or_else(|| panic!("No tool {name}"));
        tool.call_text(arguments).await.unwrap()
    }

    /// The latest screen, redacted, after a first `observe` when there's none yet.
    pub async fn screen(&self) -> Snapshot {
        if let Some(latest) = self.tools.latest() {
            return latest;
        }
        self.call("observe", "").await;
        self.tools.latest().unwrap()
    }

    pub fn actions(&self) -> Vec<Action> {
        self.recorder
            .trace()
            .entries()
            .iter()
            .filter_map(|entry| match entry {
                Entry::Action(action) => Some(action.clone()),
                _ => None,
            })
            .collect()
    }
}

/// The ref of the first element whose label, text or identifier is `name`, as the agent writes
/// it.
pub fn ref_of(snapshot: &Snapshot, name: &str) -> String {
    std::iter::once(&snapshot.root)
        .chain(&snapshot.system)
        .find_map(|root| {
            root.first(&|node| {
                [&node.label, &node.text, &node.identifier]
                    .iter()
                    .any(|value| value.as_deref() == Some(name))
            })
        })
        .unwrap_or_else(|| panic!("No {name} on the screen"))
        .r#ref
        .to_string()
}

/// Records what it was asked to relaunch with.
#[derive(Debug, Default)]
pub struct FakeRelauncher {
    recorded: Mutex<Vec<bool>>,
}

impl FakeRelauncher {
    pub fn requests(&self) -> Vec<bool> {
        lock(&self.recorded).clone()
    }
}

#[async_trait]
impl AppRelauncher for FakeRelauncher {
    async fn relaunch(&self, clear_state: bool) -> Result<(), CrampetError> {
        lock(&self.recorded).push(clear_state);
        Ok(())
    }
}

// MARK: - FillSecretTests' fakes

pub const VALUE: &str = "hunter2-Zq9!";
/// Contained in `VALUE`, so the longer secret has to win where both match.
pub const PIN: &str = "hunter2";

#[derive(Debug)]
pub struct Secrets;

#[async_trait]
impl SecretProvider for Secrets {
    async fn secret(&self, name: &str) -> Result<String, CrampetError> {
        match name {
            "PASSWORD" => Ok(VALUE.into()),
            "PIN" => Ok(PIN.into()),
            _ => Err(
                CrampetError::new(Code::SecretNotFound, format!("No secret {name}"))
                    .with_hint(format!("Set SECRET_{name}")),
            ),
        }
    }
}

/// A sign-in screen whose password field shows what was typed, as an unmasked field does, or
/// bullets when `masked`; with `failing`, typing is refused with an error that quotes the text,
/// as a driver might. Each picture records what the field held when it was taken.
#[derive(Debug, Default)]
pub struct EchoDriver {
    failing: bool,
    masked: bool,
    typed: Mutex<Vec<String>>,
    captures: Mutex<Vec<Option<String>>>,
    /// Set to make the app quit: snapshots are then `APP_NOT_RUNNING`.
    pub gone: Mutex<bool>,
}

impl EchoDriver {
    pub fn failing() -> Self {
        Self {
            failing: true,
            ..Self::default()
        }
    }

    pub fn masked() -> Self {
        Self {
            masked: true,
            ..Self::default()
        }
    }

    pub fn typed_texts(&self) -> Vec<String> {
        lock(&self.typed).clone()
    }

    pub fn screenshots_taken(&self) -> usize {
        lock(&self.captures).len()
    }

    pub fn field_in_pictures(&self) -> Vec<Option<String>> {
        lock(&self.captures).clone()
    }
}

#[async_trait]
impl ScreenOnlyDriver for EchoDriver {
    async fn snapshot(
        &self,
        _app_id: &str,
        generation: u64,
        _including_system_surfaces: bool,
    ) -> Result<Snapshot, CrampetError> {
        if *lock(&self.gone) {
            return Err(CrampetError::new(
                Code::AppNotRunning,
                "The app isn't running",
            ));
        }
        let typed = lock(&self.typed).last().cloned();
        let shown = if self.masked {
            typed.map(|typed| "•".repeat(typed.chars().count()))
        } else {
            typed
        };
        let mut field = Element::new(Role::TextField, "TextField").identifier("signIn.password");
        field.label = shown;
        Ok(stacking(
            &[
                field,
                Element::new(Role::Button, "Button")
                    .identifier("signIn.submit")
                    .label("Sign in"),
            ],
            &[],
            generation,
        ))
    }

    async fn act(
        &self,
        action: &ElementAction,
        target: &ElementTarget,
        _app_id: &str,
        _timeout: Duration,
    ) -> Result<ActionOutcome, CrampetError> {
        let ElementTarget::Element { expected_frame, .. } = target else {
            return Err(CrampetError::new(Code::Internal, "Only element targets"));
        };
        if let ElementAction::TypeText { text, .. } = action {
            if self.failing {
                return Err(CrampetError::new(
                    Code::TargetNotFound,
                    format!(r#"No field to type "{text}" into"#),
                )
                .with_hint(format!("Typed {text}")));
            }
            lock(&self.typed).push(text.clone());
        }
        Ok(ActionOutcome {
            method: Method::Element,
            resolved_frame: *expected_frame,
            matches: 1,
        })
    }

    async fn screen_frame(&self, _scale: f64) -> Result<DeviceFrame, CrampetError> {
        let field = lock(&self.typed).last().cloned();
        lock(&self.captures).push(field);
        Ok(DeviceFrame {
            jpeg: vec![0xFF, 0xD8, 0xFF, 0xD9],
            size: Size::new(200.0, 400.0),
            captured_at: SystemTime::now(),
        })
    }
}

/// `driver`'s session as Swift's test `DeviceSession(driver)`: app `"app"`, settling within 2 s.
pub fn default_session<T: ScreenOnlyDriver>(driver: &Arc<T>) -> Arc<DeviceSession> {
    Arc::new(session(ui_driver(driver), Duration::from_secs(2)))
}

pub fn no_variables() -> HashMap<String, String> {
    HashMap::new()
}
