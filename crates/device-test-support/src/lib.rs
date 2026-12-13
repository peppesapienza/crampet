//! Fakes of crampet-device's ports for tests, here and in other crates.

use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, SystemTime};

use async_trait::async_trait;
use crampet_device::{
    ActionOutcome, AlertAction, AppState, DeviceAlert, DeviceButton, DeviceFrame, DeviceSession,
    ElementAction, ElementNode, ElementRef, ElementTarget, Frames, Method, SessionTiming, Snapshot,
    UiDriver, UiDriverHealth,
};
use crampet_primitives::error::Code;
use crampet_primitives::{CrampetError, Point, Rect, Role, Size};

/// A fake `UiDriver` that only shows screens, acts on elements and hides the keyboard; the rest
/// of the port fails with `UNSUPPORTED` unless the fake overrides it. Wrap one in `ScreenOnly`
/// (or call `ui_driver`) to use it as a `UiDriver`: Rust can't implement a foreign trait for
/// every implementor of this one.
#[async_trait]
pub trait ScreenOnlyDriver: Send + Sync + 'static {
    async fn snapshot(
        &self,
        app_id: &str,
        generation: u64,
        including_system_surfaces: bool,
    ) -> Result<Snapshot, CrampetError>;

    async fn act(
        &self,
        action: &ElementAction,
        target: &ElementTarget,
        app_id: &str,
        timeout: Duration,
    ) -> Result<ActionOutcome, CrampetError>;

    async fn hide_keyboard(&self, _app_id: &str) -> Result<(), CrampetError> {
        Ok(())
    }

    async fn health(&self) -> Result<UiDriverHealth, CrampetError> {
        Err(unsupported::<Self>("health"))
    }

    async fn app_state(&self, _app_id: &str) -> Result<AppState, CrampetError> {
        Err(unsupported::<Self>("appState"))
    }

    async fn activate(&self, _app_id: &str) -> Result<AppState, CrampetError> {
        Err(unsupported::<Self>("activate"))
    }

    async fn swipe(
        &self,
        _start: Point,
        _end: Point,
        _duration: Duration,
    ) -> Result<(), CrampetError> {
        Err(unsupported::<Self>("swipe"))
    }

    async fn alert(
        &self,
        _app_id: &str,
        _timeout: Duration,
    ) -> Result<Option<DeviceAlert>, CrampetError> {
        Err(unsupported::<Self>("alert"))
    }

    async fn handle_alert(
        &self,
        _action: &AlertAction,
        _app_id: &str,
        _timeout: Duration,
    ) -> Result<DeviceAlert, CrampetError> {
        Err(unsupported::<Self>("handleAlert"))
    }

    async fn press_button(&self, _button: DeviceButton) -> Result<(), CrampetError> {
        Err(unsupported::<Self>("pressButton"))
    }

    async fn screen_frame(&self, _scale: f64) -> Result<DeviceFrame, CrampetError> {
        Err(CrampetError::new(
            Code::Unsupported,
            "This driver can't mirror the screen",
        ))
    }
}

#[track_caller]
fn unsupported<T: ?Sized>(call: &str) -> CrampetError {
    let name = std::any::type_name::<T>();
    let name = name.rsplit("::").next().unwrap_or(name);
    CrampetError::new(Code::Unsupported, format!("{name} has no {call}"))
}

/// A `ScreenOnlyDriver` as a `UiDriver`.
#[derive(Debug)]
pub struct ScreenOnly<T>(pub Arc<T>);

/// `driver` as the `UiDriver` a session takes, sharing it with the test.
pub fn ui_driver<T: ScreenOnlyDriver>(driver: &Arc<T>) -> Arc<dyn UiDriver> {
    Arc::new(ScreenOnly(driver.clone()))
}

#[async_trait]
impl<T: ScreenOnlyDriver> UiDriver for ScreenOnly<T> {
    async fn health(&self) -> Result<UiDriverHealth, CrampetError> {
        self.0.health().await
    }

    async fn app_state(&self, app_id: &str) -> Result<AppState, CrampetError> {
        self.0.app_state(app_id).await
    }

    async fn activate(&self, app_id: &str) -> Result<AppState, CrampetError> {
        self.0.activate(app_id).await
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

    async fn swipe(
        &self,
        start: Point,
        end: Point,
        duration: Duration,
    ) -> Result<(), CrampetError> {
        self.0.swipe(start, end, duration).await
    }

    async fn alert(
        &self,
        app_id: &str,
        timeout: Duration,
    ) -> Result<Option<DeviceAlert>, CrampetError> {
        self.0.alert(app_id, timeout).await
    }

    async fn handle_alert(
        &self,
        action: &AlertAction,
        app_id: &str,
        timeout: Duration,
    ) -> Result<DeviceAlert, CrampetError> {
        self.0.handle_alert(action, app_id, timeout).await
    }

    async fn press_button(&self, button: DeviceButton) -> Result<(), CrampetError> {
        self.0.press_button(button).await
    }

    async fn hide_keyboard(&self, app_id: &str) -> Result<(), CrampetError> {
        self.0.hide_keyboard(app_id).await
    }

    async fn screen_frame(&self, scale: f64) -> Result<DeviceFrame, CrampetError> {
        self.0.screen_frame(scale).await
    }
}

/// A driver with only a screen to capture: the picture it's told to `show`, counting captures.
#[derive(Debug, Default)]
pub struct PictureDriver {
    state: Mutex<PictureState>,
}

#[derive(Debug, Default)]
struct PictureState {
    jpeg: Vec<u8>,
    captures: usize,
    failures: usize,
}

impl PictureDriver {
    /// From now on the screen is `jpeg`.
    pub fn show(&self, jpeg: &[u8]) {
        self.state().jpeg = jpeg.to_vec();
    }

    /// The next `count` captures fail, as a busy driver's do.
    pub fn fail(&self, count: usize) {
        self.state().failures = count;
    }

    pub fn captures(&self) -> usize {
        self.state().captures
    }

    fn state(&self) -> std::sync::MutexGuard<'_, PictureState> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn picture(&self) -> Option<Vec<u8>> {
        let mut state = self.state();
        state.captures += 1;
        if state.failures > 0 {
            state.failures -= 1;
            return None;
        }
        Some(state.jpeg.clone())
    }
}

#[async_trait]
impl ScreenOnlyDriver for PictureDriver {
    async fn snapshot(&self, _: &str, _: u64, _: bool) -> Result<Snapshot, CrampetError> {
        Err(unsupported::<Self>("snapshot"))
    }

    async fn act(
        &self,
        _: &ElementAction,
        _: &ElementTarget,
        _: &str,
        _: Duration,
    ) -> Result<ActionOutcome, CrampetError> {
        Err(unsupported::<Self>("act"))
    }

    async fn screen_frame(&self, _scale: f64) -> Result<DeviceFrame, CrampetError> {
        let jpeg = self
            .picture()
            .ok_or_else(|| CrampetError::new(Code::Internal, "No screenshot"))?;
        Ok(DeviceFrame {
            jpeg,
            size: Size::new(98.0, 213.0),
            captured_at: SystemTime::now(),
        })
    }
}

/// An element of a scripted screen; `stacking` places it unless it has a `frame`.
#[derive(Debug, Clone)]
pub struct Element {
    pub role: Role,
    pub native_type: String,
    pub identifier: Option<String>,
    pub label: Option<String>,
    pub placeholder: Option<String>,
    pub frame: Option<Rect>,
}

impl Element {
    pub fn new(role: Role, native_type: &str) -> Self {
        Self {
            role,
            native_type: native_type.to_owned(),
            identifier: None,
            label: None,
            placeholder: None,
            frame: None,
        }
    }

    #[must_use]
    pub fn identifier(mut self, identifier: &str) -> Self {
        self.identifier = Some(identifier.to_owned());
        self
    }

    #[must_use]
    pub fn label(mut self, label: &str) -> Self {
        self.label = Some(label.to_owned());
        self
    }

    #[must_use]
    pub fn placeholder(mut self, placeholder: &str) -> Self {
        self.placeholder = Some(placeholder.to_owned());
        self
    }

    #[must_use]
    pub fn frame(mut self, frame: Rect) -> Self {
        self.frame = Some(frame);
        self
    }
}

/// Shows `screens[0]` until the first action, then each next screen in turn; records actions.
#[derive(Debug)]
pub struct ScriptedDriver {
    screens: Vec<Vec<Element>>,
    system: Vec<Element>,
    system_from_screen: usize,
    state: Mutex<ScriptedState>,
}

#[derive(Debug, Default)]
struct ScriptedState {
    screen: usize,
    actions: Vec<String>,
    snapshots: Vec<bool>,
}

impl ScriptedDriver {
    pub fn new(screens: Vec<Vec<Element>>) -> Self {
        Self::with_system(screens, Vec::new(), 0)
    }

    /// `system` shows over every screen from `system_from_screen` on.
    pub fn with_system(
        screens: Vec<Vec<Element>>,
        system: Vec<Element>,
        system_from_screen: usize,
    ) -> Self {
        Self {
            screens,
            system,
            system_from_screen,
            state: Mutex::new(ScriptedState::default()),
        }
    }

    fn state(&self) -> std::sync::MutexGuard<'_, ScriptedState> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Each action as `<action> <query> expected <frame>`, in order.
    pub fn actions(&self) -> Vec<String> {
        self.state().actions.clone()
    }

    /// Whether each snapshot was asked with its system surfaces, in order.
    pub fn snapshots(&self) -> Vec<bool> {
        self.state().snapshots.clone()
    }
}

#[async_trait]
impl ScreenOnlyDriver for ScriptedDriver {
    async fn snapshot(
        &self,
        _app_id: &str,
        generation: u64,
        including_system_surfaces: bool,
    ) -> Result<Snapshot, CrampetError> {
        let screen = {
            let mut state = self.state();
            state.snapshots.push(including_system_surfaces);
            state.screen.min(self.screens.len() - 1)
        };
        let system = if including_system_surfaces && screen >= self.system_from_screen {
            self.system.as_slice()
        } else {
            &[]
        };
        Ok(stacking(&self.screens[screen], system, generation))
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
        let verb = action_verb(action);
        let expected = expected_frame.map_or_else(String::new, |frame| {
            format!(
                " expected ({:?}, {:?}, {:?}, {:?})",
                frame.x, frame.y, frame.width, frame.height
            )
        });
        let mut state = self.state();
        state.actions.push(format!("{verb} {query}{expected}"));
        state.screen += 1;
        Ok(ActionOutcome {
            method: Method::Element,
            resolved_frame: *expected_frame,
            matches: 1,
        })
    }
}

/// An action as Swift prints the enum case (`tap`), or `type "…" (replace)` for typing.
pub fn action_verb(action: &ElementAction) -> String {
    match action {
        ElementAction::Tap => "tap".to_owned(),
        ElementAction::DoubleTap => "doubleTap".to_owned(),
        ElementAction::LongPress(duration) => format!("longPress({duration:?})"),
        ElementAction::TypeText { text, replace } => {
            format!(
                "type \"{text}\"{}",
                if *replace { " (replace)" } else { "" }
            )
        }
        ElementAction::Clear => "clear".to_owned(),
        ElementAction::ScrollIntoView => "scrollIntoView".to_owned(),
    }
}

/// App `"app"` on a 400×800 screen with `elements` stacked 40 points apart (unless they have a
/// frame), refs numbered in pre-order from e1 (the application).
pub fn stacking(elements: &[Element], system: &[Element], generation: u64) -> Snapshot {
    let mut next = 2; // e1 is the application.
    let mut node = |element: &Element, index: usize| {
        let r#ref = ElementRef::new(next);
        next += 1;
        #[expect(clippy::cast_precision_loss, reason = "a handful of rows")]
        let y = index as f64 * 40.0;
        ElementNode {
            identifier: element.identifier.clone(),
            label: element.label.clone(),
            text: (element.role == Role::StaticText)
                .then(|| element.label.clone())
                .flatten(),
            placeholder: element.placeholder.clone(),
            ..ElementNode::new(
                r#ref,
                element.role,
                element.native_type.clone(),
                element.frame.unwrap_or(Rect::new(0.0, y, 100.0, 40.0)),
            )
        }
    };
    let children: Vec<ElementNode> = elements
        .iter()
        .enumerate()
        .map(|(index, element)| node(element, index))
        .collect();
    let system: Vec<ElementNode> = system
        .iter()
        .enumerate()
        .map(|(index, element)| node(element, index))
        .collect();
    app(children, system, generation)
}

/// App `"app"` on a 400×800 screen with `children` under the application, e1.
pub fn app(children: Vec<ElementNode>, system: Vec<ElementNode>, generation: u64) -> Snapshot {
    let root = ElementNode::new(
        ElementRef::new(1),
        Role::Application,
        "Application",
        Rect::new(0.0, 0.0, 400.0, 800.0),
    )
    .with_children(children);
    Snapshot {
        generation,
        app_id: "app".to_owned(),
        root,
        system,
        screen: Size::new(400.0, 800.0),
        taken_at: SystemTime::now(),
    }
}

/// A session on app `"app"` that polls every 10 ms, so tests settle quickly.
pub fn session(driver: Arc<dyn UiDriver>, settle_timeout: Duration) -> DeviceSession {
    DeviceSession::with_timing(
        "app",
        driver,
        SessionTiming {
            settle_timeout,
            poll_interval: Duration::from_millis(10),
            ..SessionTiming::default()
        },
    )
}

/// The first `count` frames; dropping `frames` afterwards ends a stream that is polling.
pub async fn take(mut frames: Frames, count: usize) -> Result<Vec<DeviceFrame>, CrampetError> {
    let mut taken = Vec::new();
    while taken.len() < count {
        match frames.next().await {
            Some(frame) => taken.push(frame?),
            None => break,
        }
    }
    Ok(taken)
}
