//! One step of a flow and its action.

use std::collections::BTreeMap;
use std::fmt;
use std::time::Duration;

use crampet_primitives::{CrampetError, FlowId, IdSegment, Keyword};

use crate::app_launch::AppLaunch;
use crate::flow::flow_invalid;
use crate::selector::{ElementSelector, Grade, TextMatch};
use crate::template::{Template, Variable};

/// Unique within its flow and stable across edits, e.g. `s4`: letters, digits, `-` and `_`.
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct StepId(pub String);

impl StepId {
    pub fn as_str(&self) -> &str {
        &self.0
    }

    pub(crate) fn is_well_formed(&self) -> bool {
        self.0.is_id_segment()
    }
}

impl From<&str> for StepId {
    fn from(raw: &str) -> Self {
        Self(raw.to_owned())
    }
}

impl fmt::Display for StepId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

/// One step of a flow: what it's for (`intent`) and exactly one action. Patches address steps by
/// `id`, never by position (docs/04-flow-format.md, Step fields).
#[derive(Debug, Clone, PartialEq)]
pub struct Step {
    pub id: StepId,
    /// What the step is for, so a heal can change *how* it's done without changing *what* it does.
    pub intent: String,
    pub action: Action,
    /// When the step's element doesn't show within the timeout, skip the step instead of failing.
    pub is_optional: bool,
    /// How long the step waits for its element (D14); `None` is the project's default.
    pub timeout: Option<Duration>,
    /// Heals may not remove or loosen it (boundary 6).
    pub is_locked: bool,
    /// A note for humans; YAML comments aren't kept, so notes go here.
    pub note: Option<String>,
}

impl Step {
    /// A step with the defaults: not optional, the project's timeout, not locked, no note.
    pub fn new(id: impl Into<StepId>, intent: &str, action: Action) -> Result<Self, CrampetError> {
        Self::with(
            id.into(),
            intent.to_owned(),
            action,
            false,
            None,
            false,
            None,
        )
    }

    /// `FLOW_INVALID` for a malformed id, an empty intent, a timeout that isn't positive, an
    /// optional step that's locked or an assertion, or a timeout on an action that doesn't wait.
    pub fn with(
        id: StepId,
        intent: String,
        action: Action,
        is_optional: bool,
        timeout: Option<Duration>,
        is_locked: bool,
        note: Option<String>,
    ) -> Result<Self, CrampetError> {
        if !id.is_well_formed() {
            return Err(flow_invalid(format!("`{id}` isn't a valid step id"))
                .with_hint("Use letters, digits, `-` and `_`, e.g. s4"));
        }
        if intent.chars().all(char::is_whitespace) {
            return Err(flow_invalid("Every step needs an `intent`"));
        }
        if let Some(timeout) = timeout {
            if timeout.is_zero() {
                return Err(flow_invalid("`timeoutMs` must be more than 0"));
            }
            if !action.waits() {
                return Err(flow_invalid(format!(
                    "`{}` doesn't wait, so it can't have `timeoutMs`",
                    action.kind().as_str()
                )));
            }
        }
        if is_optional {
            if is_locked {
                return Err(flow_invalid("A locked step can't be optional"));
            }
            if action.is_assertion() {
                return Err(
                    flow_invalid("An assertion can't be optional: it would never fail")
                        .with_hint("Use waitFor for something that may or may not show"),
                );
            }
        }
        Ok(Self {
            id,
            intent,
            action,
            is_optional,
            timeout,
            is_locked,
            note,
        })
    }

    /// The selector's grade, for steps that find an element; `None` for the others.
    pub fn grade(&self) -> Option<Grade> {
        self.action.selector().map(ElementSelector::grade)
    }
}

/// What a step does: M1's core set (D13). The rest of the v0 actions come later, each with its
/// runner support.
#[derive(Debug, Clone, PartialEq)]
pub enum Action {
    LaunchApp(AppLaunch),
    TapOn(Target),
    InputText(InputText),
    HideKeyboard,
    ScrollUntilVisible(ScrollUntilVisible),
    /// Wait for an element to show or go, when no action on it follows.
    WaitFor(WaitFor),
    AssertVisible(ElementSelector),
    AssertNotVisible(ElementSelector),
    AssertText(AssertText),
    /// Answer an alert that's part of the journey. OS noise is the runner's (D15).
    HandleAlert(AlertResponse),
    /// Run another flow here, e.g. sign-in.
    RunFlow(RunFlow),
}

/// Which action it is; its keyword is its key in a flow file.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Kind {
    LaunchApp,
    TapOn,
    InputText,
    HideKeyboard,
    ScrollUntilVisible,
    WaitFor,
    AssertVisible,
    AssertNotVisible,
    AssertText,
    HandleAlert,
    RunFlow,
}

impl Keyword for Kind {
    const ALL: &'static [Self] = &[
        Self::LaunchApp,
        Self::TapOn,
        Self::InputText,
        Self::HideKeyboard,
        Self::ScrollUntilVisible,
        Self::WaitFor,
        Self::AssertVisible,
        Self::AssertNotVisible,
        Self::AssertText,
        Self::HandleAlert,
        Self::RunFlow,
    ];

    fn as_str(self) -> &'static str {
        match self {
            Self::LaunchApp => "launchApp",
            Self::TapOn => "tapOn",
            Self::InputText => "inputText",
            Self::HideKeyboard => "hideKeyboard",
            Self::ScrollUntilVisible => "scrollUntilVisible",
            Self::WaitFor => "waitFor",
            Self::AssertVisible => "assertVisible",
            Self::AssertNotVisible => "assertNotVisible",
            Self::AssertText => "assertText",
            Self::HandleAlert => "handleAlert",
            Self::RunFlow => "runFlow",
        }
    }
}

impl Action {
    pub fn kind(&self) -> Kind {
        match self {
            Self::LaunchApp(_) => Kind::LaunchApp,
            Self::TapOn(_) => Kind::TapOn,
            Self::InputText(_) => Kind::InputText,
            Self::HideKeyboard => Kind::HideKeyboard,
            Self::ScrollUntilVisible(_) => Kind::ScrollUntilVisible,
            Self::WaitFor(_) => Kind::WaitFor,
            Self::AssertVisible(_) => Kind::AssertVisible,
            Self::AssertNotVisible(_) => Kind::AssertNotVisible,
            Self::AssertText(_) => Kind::AssertText,
            Self::HandleAlert(_) => Kind::HandleAlert,
            Self::RunFlow(_) => Kind::RunFlow,
        }
    }

    /// Checks the app's state rather than changing it. Heals may not weaken these (boundary 6).
    pub fn is_assertion(&self) -> bool {
        matches!(
            self,
            Self::AssertVisible(_) | Self::AssertNotVisible(_) | Self::AssertText(_)
        )
    }

    /// Waits for an element or an alert, so `timeoutMs` applies (D14).
    pub fn waits(&self) -> bool {
        match self {
            Self::TapOn(_)
            | Self::WaitFor(_)
            | Self::AssertVisible(_)
            | Self::AssertNotVisible(_)
            | Self::AssertText(_)
            | Self::HandleAlert(_) => true,
            Self::InputText(input) => input.target.is_some(),
            Self::LaunchApp(_)
            | Self::HideKeyboard
            | Self::ScrollUntilVisible(_)
            | Self::RunFlow(_) => false,
        }
    }

    /// The element a step acts on, with the selectors to fall back to, for the steps that act on
    /// one.
    pub fn target(&self) -> Option<&Target> {
        match self {
            Self::TapOn(target) => Some(target),
            Self::InputText(input) => input.target.as_ref(),
            Self::ScrollUntilVisible(scroll) => Some(&scroll.target),
            Self::WaitFor(_)
            | Self::AssertVisible(_)
            | Self::AssertNotVisible(_)
            | Self::AssertText(_)
            | Self::LaunchApp(_)
            | Self::HideKeyboard
            | Self::HandleAlert(_)
            | Self::RunFlow(_) => None,
        }
    }

    /// The main selector of a step that finds an element.
    pub fn selector(&self) -> Option<&ElementSelector> {
        match self {
            Self::TapOn(_) | Self::InputText(_) | Self::ScrollUntilVisible(_) => {
                self.target().map(|target| &target.selector)
            }
            Self::WaitFor(wait) => Some(&wait.selector),
            Self::AssertVisible(selector) | Self::AssertNotVisible(selector) => Some(selector),
            Self::AssertText(assertion) => Some(&assertion.selector),
            Self::LaunchApp(_) | Self::HideKeyboard | Self::HandleAlert(_) | Self::RunFlow(_) => {
                None
            }
        }
    }
}

/// The element an action acts on: `selector`, else the first of `fallbacks` that matches. A
/// fallback hit passes with a warning ("selector drift").
#[derive(Debug, Clone, PartialEq)]
pub struct Target {
    pub selector: ElementSelector,
    pub fallbacks: Vec<ElementSelector>,
}

impl Target {
    pub fn new(selector: ElementSelector) -> Self {
        Self::with_fallbacks(selector, Vec::new())
    }

    pub fn with_fallbacks(selector: ElementSelector, fallbacks: Vec<ElementSelector>) -> Self {
        Self {
            selector,
            fallbacks,
        }
    }
}

/// Implements `Keyword` for a closed set of words a flow file spells.
macro_rules! keywords {
    ($type:ty { $($case:ident => $word:literal),+ $(,)? }) => {
        impl Keyword for $type {
            const ALL: &'static [Self] = &[$(Self::$case),+];

            fn as_str(self) -> &'static str {
                match self {
                    $(Self::$case => $word),+
                }
            }
        }
    };
}

pub(crate) use keywords;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum Mode {
    /// Clear the field, then type.
    #[default]
    Replace,
    Append,
}

keywords!(Mode { Replace => "replace", Append => "append" });

#[derive(Debug, Clone, PartialEq)]
pub struct InputText {
    /// The field to type into; `None` types into the focused one.
    pub target: Option<Target>,
    /// May use `${secrets.…}`: the runner types it and logs it redacted.
    pub text: Template,
    pub mode: Mode,
}

impl InputText {
    pub fn new(target: Option<Target>, text: Template, mode: Mode) -> Self {
        Self { target, text, mode }
    }
}

/// Which way the content moves into view: `down` scrolls towards the end of a list.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum Direction {
    Up,
    #[default]
    Down,
    Left,
    Right,
}

keywords!(Direction { Up => "up", Down => "down", Left => "left", Right => "right" });

#[derive(Debug, Clone, PartialEq)]
pub struct ScrollUntilVisible {
    pub target: Target,
    pub direction: Direction,
    pub max_scrolls: i64,
}

impl ScrollUntilVisible {
    pub const DEFAULT_MAX_SCROLLS: i64 = 10;

    /// `FLOW_INVALID` unless `max_scrolls` is at least 1.
    pub fn new(
        target: Target,
        direction: Direction,
        max_scrolls: i64,
    ) -> Result<Self, CrampetError> {
        if max_scrolls < 1 {
            return Err(flow_invalid("`maxScrolls` must be at least 1"));
        }
        Ok(Self {
            target,
            direction,
            max_scrolls,
        })
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum WaitState {
    #[default]
    Visible,
    Absent,
}

keywords!(WaitState { Visible => "visible", Absent => "absent" });

#[derive(Debug, Clone, PartialEq)]
pub struct WaitFor {
    pub selector: ElementSelector,
    pub state: WaitState,
}

impl WaitFor {
    pub fn new(selector: ElementSelector, state: WaitState) -> Self {
        Self { selector, state }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct AssertText {
    pub selector: ElementSelector,
    /// What the element's text must be (`equals`), contain or match.
    pub expected: TextMatch,
}

impl AssertText {
    /// `FLOW_INVALID` for a secret in `expected`: assertions are logged.
    pub fn new(selector: ElementSelector, expected: TextMatch) -> Result<Self, CrampetError> {
        if expected.contains_secret() {
            return Err(flow_invalid("An assertion can't use ${secrets.…}"));
        }
        Ok(Self { selector, expected })
    }
}

/// How to answer an alert (system or the app's own).
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum AlertResponse {
    /// The agreeing button (Allow, OK…).
    Accept,
    /// The declining button (Don't Allow, Cancel…).
    Dismiss,
    Tap(String),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RunFlow {
    pub reference: FlowId,
    pub vars: BTreeMap<String, Template>,
}

impl RunFlow {
    /// `FLOW_INVALID` for a malformed `reference`, a bad variable name, or a secret passed as a
    /// var (the called flow would log it).
    pub fn new(reference: FlowId, vars: BTreeMap<String, Template>) -> Result<Self, CrampetError> {
        if !reference.is_well_formed() {
            return Err(flow_invalid(format!("`{reference}` isn't a valid flow id")));
        }
        for (name, value) in &vars {
            if Variable::new(&format!("vars.{name}")).is_err() {
                return Err(flow_invalid(format!(
                    "`{name}` isn't a valid variable name"
                )));
            }
            if value.contains_secret() {
                return Err(flow_invalid("`runFlow` can't pass ${secrets.…} as a var")
                    .with_hint("The called flow can read the secret itself"));
            }
        }
        Ok(Self { reference, vars })
    }
}
