//! A fake app on a fake 400×800 device, as both its `UiDriver` and its `DeviceLifecycle`.

use std::collections::{HashMap, HashSet};
use std::path::Path;
use std::sync::{Mutex, MutexGuard, PoisonError};
use std::time::{Duration, SystemTime};

use async_trait::async_trait;
use crampet_device::{
    ActionOutcome, AlertAction, AppState, BootedDevice, CrashReport, DeviceAlert, DeviceButton,
    DeviceId, DeviceInfo, DeviceLifecycle, DeviceRecording, DeviceSettings, DeviceSpec,
    ElementAction, ElementNode, ElementRef, ElementTarget, HeldDevices, LogLine, Method, Snapshot,
    Traits, UiDriver, UiDriverHealth,
};
use crampet_device_test_support::action_verb;
use crampet_primitives::error::Code;
use crampet_primitives::{CrampetError, Keyword, Permission, Point, Rect, Role, Size, permission};

#[derive(Debug, Clone)]
pub struct FakeElement {
    pub role: Role,
    pub identifier: Option<String>,
    pub label: Option<String>,
    pub text: Option<String>,
    pub next: Option<String>,
    /// A prompt the first tap shows instead of doing anything else, as if the prompt swallowed
    /// it.
    pub prompt: Option<DeviceAlert>,
    /// Whether the driver refuses the first tap as covered (`TARGET_NOT_HITTABLE`).
    pub refuses_once: bool,
    pub crashes: bool,
    /// Scrolls with its screen's list: placed by its position in the list, not stacked.
    pub in_list: bool,
    /// Slides 10 points further down with each snapshot asked for, until this many have been,
    /// as a view that is still settling after a transition.
    pub moves_until_snapshot: usize,
    /// Missing from every snapshot before this one (counting them all), as an element of the
    /// next screen that isn't in yet mid-transition.
    pub appears_at_snapshot: usize,
    /// Missing from this snapshot on, as an element of the outgoing screen.
    pub gone_at_snapshot: usize,
}

impl FakeElement {
    pub fn new(role: Role) -> Self {
        Self {
            role,
            identifier: None,
            label: None,
            text: None,
            next: None,
            prompt: None,
            refuses_once: false,
            crashes: false,
            in_list: false,
            moves_until_snapshot: 0,
            appears_at_snapshot: 0,
            gone_at_snapshot: usize::MAX,
        }
    }

    pub fn button(label: &str, id: Option<&str>, next: Option<&str>) -> Self {
        Self {
            identifier: id.map(str::to_owned),
            label: Some(label.to_owned()),
            next: next.map(str::to_owned),
            ..Self::new(Role::Button)
        }
    }

    pub fn field(id: &str, secure: bool) -> Self {
        Self {
            identifier: Some(id.to_owned()),
            ..Self::new(if secure {
                Role::SecureTextField
            } else {
                Role::TextField
            })
        }
    }

    pub fn text(text: &str, id: Option<&str>) -> Self {
        Self {
            identifier: id.map(str::to_owned),
            label: Some(text.to_owned()),
            text: Some(text.to_owned()),
            ..Self::new(Role::StaticText)
        }
    }

    pub fn row(text: &str) -> Self {
        Self {
            in_list: true,
            ..Self::text(text, None)
        }
    }
}

#[derive(Debug)]
struct State {
    screen: String,
    running: AppState,
    values: HashMap<String, String>,
    prompt: Option<DeviceAlert>,
    scroll_offset: f64,
    crashed: Option<CrashReport>,
    /// The field with keyboard focus: the last one typed into.
    focused: Option<String>,
    /// Elements (by label) whose one-off prompt or refusal has happened.
    spent: HashSet<String>,
    log: Vec<String>,
    /// How many snapshots were asked for; the fake's own look at the screen in `act` isn't one.
    snapshots: usize,
    /// The frame each tap expected its element to have.
    tapped_frames: Vec<Rect>,
    /// Whether the system prompts that can be prevented are (`prepare`).
    prevents_prompts: bool,
}

/// A fake app on a fake 400×800 device, as both its `UiDriver` and its `DeviceLifecycle`: named
/// screens of elements stacked 60 points apart, taps that move between screens or show prompts,
/// fields that keep what's typed, a list that scrolls 300 points a swipe, and a log of every
/// call that changes something.
#[derive(Debug)]
pub struct FakeDevice {
    screens: HashMap<String, Vec<FakeElement>>,
    /// Prompts that show when their screen is reached.
    prompts: HashMap<String, DeviceAlert>,
    /// Prompts that show when their screen is reached unless system prompts are prevented.
    preventable: HashMap<String, DeviceAlert>,
    state: Mutex<State>,
    /// How long each snapshot takes, as a real one does (50–110 ms on iOS).
    snapshot_takes: Duration,
}

const SCREEN: Size = Size {
    width: 400.0,
    height: 800.0,
};

impl FakeDevice {
    pub fn new(screens: HashMap<String, Vec<FakeElement>>, start: &str) -> Self {
        Self {
            screens,
            prompts: HashMap::new(),
            preventable: HashMap::new(),
            state: Mutex::new(State {
                screen: start.to_owned(),
                running: AppState::Foreground,
                values: HashMap::new(),
                prompt: None,
                scroll_offset: 0.0,
                crashed: None,
                focused: None,
                spent: HashSet::new(),
                log: Vec::new(),
                snapshots: 0,
                tapped_frames: Vec::new(),
                prevents_prompts: false,
            }),
            snapshot_takes: Duration::ZERO,
        }
    }

    #[must_use]
    pub fn prompts(mut self, prompts: &[(&str, DeviceAlert)]) -> Self {
        self.prompts = prompts
            .iter()
            .map(|(screen, alert)| ((*screen).to_owned(), alert.clone()))
            .collect();
        self
    }

    #[must_use]
    pub fn preventable(mut self, prompts: &[(&str, DeviceAlert)]) -> Self {
        self.preventable = prompts
            .iter()
            .map(|(screen, alert)| ((*screen).to_owned(), alert.clone()))
            .collect();
        self
    }

    #[must_use]
    pub fn app_state(self, app_state: AppState) -> Self {
        self.state().running = app_state;
        self
    }

    #[must_use]
    pub fn snapshot_takes(mut self, duration: Duration) -> Self {
        self.snapshot_takes = duration;
        self
    }

    fn state(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }

    pub fn log(&self) -> Vec<String> {
        self.state().log.clone()
    }

    pub fn screen(&self) -> String {
        self.state().screen.clone()
    }

    pub fn snapshots(&self) -> usize {
        self.state().snapshots
    }

    pub fn tapped_frames(&self) -> Vec<Rect> {
        self.state().tapped_frames.clone()
    }

    pub fn value(&self, identifier: &str) -> Option<String> {
        self.state().values.get(identifier).cloned()
    }

    fn shown(
        &self,
        app_id: &str,
        generation: u64,
        includes_system: bool,
    ) -> Result<Snapshot, CrampetError> {
        let state = self.state();
        if state.running != AppState::Foreground {
            return Err(CrampetError::new(
                Code::AppNotRunning,
                "The app isn't running",
            ));
        }
        let mut number = 1;
        let mut next_ref = || {
            number += 1;
            ElementRef::new(number)
        };
        let (mut stacked, mut listed) = (0.0, 0.0);
        let shown = self
            .screens
            .get(&state.screen)
            .into_iter()
            .flatten()
            .filter(|e| (e.appears_at_snapshot..e.gone_at_snapshot).contains(&state.snapshots));
        let mut nodes = Vec::new();
        for element in shown {
            let y = if element.in_list {
                let y = 100.0 + listed * 60.0 - state.scroll_offset;
                listed += 1.0;
                y
            } else {
                #[expect(clippy::cast_precision_loss, reason = "a handful of snapshots")]
                let moved = 10.0 * state.snapshots.min(element.moves_until_snapshot) as f64;
                let y = 100.0 + stacked * 60.0 + moved;
                stacked += 1.0;
                y
            };
            let focused = element.identifier.is_some() && element.identifier == state.focused;
            nodes.push(ElementNode {
                identifier: element.identifier.clone(),
                label: element.label.clone(),
                text: element.text.clone(),
                value: element
                    .identifier
                    .as_ref()
                    .and_then(|id| state.values.get(id).cloned()),
                traits: if focused {
                    Traits::ENABLED | Traits::FOCUSED
                } else {
                    Traits::ENABLED
                },
                ..ElementNode::new(
                    next_ref(),
                    element.role,
                    element.role.as_str(),
                    Rect::new(0.0, y, 400.0, 44.0),
                )
            });
        }
        let system: Vec<ElementNode> = state.prompt.as_ref().map_or_default(|prompt| {
            let alert = next_ref();
            let buttons = prompt
                .buttons
                .iter()
                .map(|button| {
                    ElementNode::new(
                        next_ref(),
                        Role::Button,
                        "button",
                        Rect::new(60.0, 450.0, 280.0, 40.0),
                    )
                    .with_label(button.clone())
                })
                .collect();
            let mut node = ElementNode::new(
                alert,
                Role::Alert,
                "alert",
                Rect::new(50.0, 300.0, 300.0, 200.0),
            )
            .with_children(buttons);
            node.label.clone_from(&prompt.title);
            vec![node]
        });
        Ok(Snapshot {
            generation,
            app_id: app_id.to_owned(),
            root: ElementNode::new(
                ElementRef::new(1),
                Role::Application,
                "application",
                Rect::from(SCREEN),
            )
            .with_children(nodes),
            system: if includes_system { system } else { Vec::new() },
            screen: SCREEN,
            taken_at: SystemTime::now(),
        })
    }

    fn enter(&self, state: &mut State, screen: &str) {
        screen.clone_into(&mut state.screen);
        state.scroll_offset = 0.0;
        state.focused = None;
        if let Some(prompt) = self.prompts.get(screen) {
            state.prompt = Some(prompt.clone());
        }
        if !state.prevents_prompts
            && let Some(prompt) = self.preventable.get(screen)
        {
            state.prompt = Some(prompt.clone());
        }
    }
}

/// An answer to a prompt as Swift prints the enum: `dismiss`, `tapButton("Later")`.
fn alert_action(action: &AlertAction) -> String {
    match action {
        AlertAction::Accept => "accept".to_owned(),
        AlertAction::Dismiss => "dismiss".to_owned(),
        AlertAction::TapButton(label) => format!("tapButton(\"{label}\")"),
    }
}

#[async_trait]
impl UiDriver for FakeDevice {
    async fn health(&self) -> Result<UiDriverHealth, CrampetError> {
        Ok(UiDriverHealth {
            driver_version: "fake".to_owned(),
            os_version: "27.0".to_owned(),
            device_name: "Fake".to_owned(),
            uptime: Duration::from_secs(1),
        })
    }

    async fn app_state(&self, _app_id: &str) -> Result<AppState, CrampetError> {
        Ok(self.state().running)
    }

    async fn activate(&self, _app_id: &str) -> Result<AppState, CrampetError> {
        Ok(AppState::Foreground)
    }

    async fn snapshot(
        &self,
        app_id: &str,
        generation: u64,
        including_system_surfaces: bool,
    ) -> Result<Snapshot, CrampetError> {
        if !self.snapshot_takes.is_zero() {
            tokio::time::sleep(self.snapshot_takes).await;
        }
        self.state().snapshots += 1;
        self.shown(app_id, generation, including_system_surfaces)
    }

    async fn act(
        &self,
        action: &ElementAction,
        target: &ElementTarget,
        app_id: &str,
        _timeout: Duration,
    ) -> Result<ActionOutcome, CrampetError> {
        let snapshot = self.shown(app_id, 0, true)?;
        let mut state = self.state();
        let ElementTarget::Element {
            query,
            expected_frame,
        } = target
        else {
            state
                .log
                .push(format!("{} {target:?}", action_verb(action)));
            return Ok(ActionOutcome {
                method: Method::Point,
                resolved_frame: None,
                matches: 1,
            });
        };
        let matches: Vec<&ElementNode> = snapshot
            .root
            .children
            .iter()
            .filter(|node| query.matches(node))
            .collect();
        let element = match matches[..] {
            [node] => self.screens.get(&state.screen).and_then(|elements| {
                elements
                    .iter()
                    .find(|e| e.identifier == node.identifier && e.label == node.label)
                    .map(|element| (node, element.clone()))
            }),
            _ => None,
        };
        let Some((node, element)) = element else {
            return Err(CrampetError::new(
                Code::TargetNotFound,
                format!("No {query}"),
            ));
        };
        match action {
            ElementAction::Tap => {
                let key = element
                    .label
                    .clone()
                    .or(element.identifier.clone())
                    .unwrap_or_default();
                if element.refuses_once && state.spent.insert(key.clone()) {
                    state.log.push(format!("refuse {query}"));
                    return Err(CrampetError::new(Code::TargetNotHittable, "Covered"));
                }
                state.log.push(format!("tap {query}"));
                if let Some(expected) = expected_frame {
                    state.tapped_frames.push(*expected);
                }
                if let Some(prompt) = &element.prompt
                    && state.spent.insert(key)
                {
                    state.prompt = Some(prompt.clone());
                    return Ok(ActionOutcome {
                        method: Method::Element,
                        resolved_frame: Some(node.frame),
                        matches: 1,
                    });
                }
                if element.crashes {
                    state.running = AppState::NotRunning;
                    state.crashed = Some(CrashReport {
                        file: "/tmp/fake.ips".into(),
                        app_id: app_id.to_owned(),
                        date: SystemTime::now(),
                        exception: Some("EXC_BREAKPOINT (SIGTRAP)".to_owned()),
                        reason: Some("Trace/BPT trap: 5".to_owned()),
                        frames: Vec::new(),
                    });
                }
                if let Some(next) = &element.next {
                    self.enter(&mut state, next);
                }
            }
            ElementAction::TypeText { text, replace } => {
                let mode = if *replace { "replacing" } else { "appending" };
                state.log.push(format!("type {mode} into {query}"));
                let key = element.identifier.unwrap_or_default();
                let before = if *replace {
                    String::new()
                } else {
                    state.values.get(&key).cloned().unwrap_or_default()
                };
                state.values.insert(key.clone(), before + text);
                state.focused = Some(key);
            }
            _ => state.log.push(format!("{} {query}", action_verb(action))),
        }
        Ok(ActionOutcome {
            method: Method::Element,
            resolved_frame: Some(node.frame),
            matches: 1,
        })
    }

    async fn swipe(
        &self,
        start: Point,
        end: Point,
        _duration: Duration,
    ) -> Result<(), CrampetError> {
        let mut state = self.state();
        state.log.push("swipe".to_owned());
        #[expect(clippy::cast_precision_loss, reason = "a handful of rows")]
        let list_length = self
            .screens
            .get(&state.screen)
            .map_or(0, |elements| elements.iter().filter(|e| e.in_list).count())
            as f64
            * 60.0;
        let limit = (list_length + 100.0 - SCREEN.height).max(0.0);
        state.scroll_offset = (state.scroll_offset + (start.y - end.y)).clamp(0.0, limit);
        Ok(())
    }

    async fn alert(
        &self,
        _app_id: &str,
        _timeout: Duration,
    ) -> Result<Option<DeviceAlert>, CrampetError> {
        Ok(self.state().prompt.clone())
    }

    async fn handle_alert(
        &self,
        action: &AlertAction,
        _app_id: &str,
        _timeout: Duration,
    ) -> Result<DeviceAlert, CrampetError> {
        let mut state = self.state();
        let Some(prompt) = state.prompt.take() else {
            return Err(CrampetError::new(Code::AlertNotFound, "No prompt"));
        };
        state.log.push(format!(
            "answer \"{}\" with {}",
            prompt.title.as_deref().unwrap_or(""),
            alert_action(action)
        ));
        Ok(prompt)
    }

    async fn press_button(&self, _button: DeviceButton) -> Result<(), CrampetError> {
        Ok(())
    }

    async fn hide_keyboard(&self, _app_id: &str) -> Result<(), CrampetError> {
        self.state().log.push("hide keyboard".to_owned());
        Ok(())
    }
}

#[async_trait]
impl DeviceLifecycle for FakeDevice {
    async fn list(&self) -> Result<Vec<DeviceInfo>, CrampetError> {
        Ok(Vec::new())
    }

    async fn boot(
        &self,
        _spec: &DeviceSpec,
        _held: &dyn HeldDevices,
    ) -> Result<BootedDevice, CrampetError> {
        Err(CrampetError::new(
            Code::Unsupported,
            "The fake doesn't boot",
        ))
    }

    async fn claim(
        &self,
        _: &DeviceId,
    ) -> Result<std::sync::Arc<dyn crampet_device::DeviceClaim>, CrampetError> {
        Ok(std::sync::Arc::new(()))
    }

    async fn delete_created(&self) -> Result<Vec<DeviceInfo>, CrampetError> {
        Ok(Vec::new())
    }

    async fn shutdown(&self, _id: &DeviceId) -> Result<(), CrampetError> {
        Ok(())
    }

    async fn install(&self, artifact: &Path, _id: &DeviceId) -> Result<(), CrampetError> {
        let name = artifact
            .file_name()
            .map_or_default(|name| name.to_string_lossy().into_owned());
        self.state().log.push(format!("install {name}"));
        Ok(())
    }

    async fn uninstall(&self, _app_id: &str, _id: &DeviceId) -> Result<(), CrampetError> {
        let mut state = self.state();
        state.log.push("uninstall".to_owned());
        state.values.clear();
        Ok(())
    }

    async fn launch(
        &self,
        _app_id: &str,
        _id: &DeviceId,
        arguments: &[String],
        environment: &HashMap<String, String>,
    ) -> Result<(), CrampetError> {
        let mut state = self.state();
        let mut env: Vec<String> = environment
            .iter()
            .map(|(name, value)| format!("\"{name}={value}\""))
            .collect();
        env.sort();
        let env = if env.is_empty() {
            String::new()
        } else {
            format!(" env [{}]", env.join(", "))
        };
        state
            .log
            .push(format!("launch {}{env}", arguments.join(" ")));
        state.running = AppState::Foreground;
        state.prompt = None;
        state.scroll_offset = 0.0;
        if self.screens.contains_key("welcome") {
            "welcome".clone_into(&mut state.screen);
        }
        Ok(())
    }

    async fn terminate(&self, _app_id: &str, _id: &DeviceId) -> Result<(), CrampetError> {
        Ok(())
    }

    async fn open_url(&self, _url: &str, _id: &DeviceId) -> Result<(), CrampetError> {
        Ok(())
    }

    async fn screenshot(&self, _id: &DeviceId) -> Result<Vec<u8>, CrampetError> {
        self.state().log.push("screenshot".to_owned());
        Ok(b"png".to_vec())
    }

    async fn prepare(&self, _id: &DeviceId, settings: &DeviceSettings) -> Result<(), CrampetError> {
        let Some(prevents) = settings.prevents_system_prompts else {
            return Ok(());
        };
        let mut state = self.state();
        state.prevents_prompts = prevents;
        state.log.push(
            if prevents {
                "prevent system prompts"
            } else {
                "show system prompts"
            }
            .to_owned(),
        );
        Ok(())
    }

    async fn set_permission(
        &self,
        permission: Permission,
        state: permission::State,
        _app_id: &str,
        _id: &DeviceId,
    ) -> Result<(), CrampetError> {
        self.state().log.push(format!(
            "permission {} {}",
            permission.as_str(),
            state.as_str()
        ));
        Ok(())
    }

    async fn start_video(
        &self,
        _id: &DeviceId,
        _file: &Path,
    ) -> Result<Box<dyn DeviceRecording>, CrampetError> {
        Err(CrampetError::new(
            Code::Unsupported,
            "The fake doesn't record",
        ))
    }

    async fn app_logs(
        &self,
        _app_id: &str,
        _id: &DeviceId,
        _since: SystemTime,
    ) -> Result<Vec<LogLine>, CrampetError> {
        Ok(Vec::new())
    }

    async fn crash_reports(
        &self,
        _app_id: &str,
        _id: &DeviceId,
        _since: SystemTime,
    ) -> Result<Vec<CrashReport>, CrampetError> {
        Ok(self.state().crashed.clone().into_iter().collect())
    }

    async fn crash_report(
        &self,
        _app_id: &str,
        _id: &DeviceId,
        _since: SystemTime,
    ) -> Result<Option<CrashReport>, CrampetError> {
        Ok(self.state().crashed.clone())
    }
}
