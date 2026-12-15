//! What an agent did on the device in one session, in order: `AgentTools` records it
//! (`TraceRecorder`) and Engine keeps it in the session's folder (`trace.json`); Authoring's
//! `Synthesizer` turns it into a flow draft, and Healing reads it as evidence (ADR-0010). Its
//! strings are redacted through the session's secret scope before they're recorded (boundary 7).
//!
//! The enums encode as Swift's synthesized `Codable` does (`{"tap":{}}`,
//! `{"stepBoundary":{"at":…,"intent":…}}`, `{"action":{"_0":…}}`), through private wire mirrors,
//! so a trace the Swift build wrote reads here.

use std::time::{Duration, SystemTime};

use crampet_primitives::CrampetError;
use crampet_primitives::error::Code;
use serde::{Deserialize, Serialize};

use crate::{ElementFingerprint, ElementRef, ScrollDirection, Snapshot};

#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
pub struct InteractionTrace {
    entries: Vec<Entry>,
}

impl InteractionTrace {
    pub fn new(entries: Vec<Entry>) -> Self {
        Self { entries }
    }

    pub fn entries(&self) -> &[Entry] {
        &self.entries
    }

    pub fn append(&mut self, entry: Entry) {
        self.entries.push(entry);
    }
}

#[expect(
    clippy::large_enum_variant,
    reason = "an action is most of a trace's entries, so boxing it would save nothing"
)]
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(from = "EntryWire", into = "EntryWire")]
pub enum Entry {
    Action(Action),
    /// The Operator declared a plan step done (`mark_step`): the actions since the last boundary
    /// are that step's, and `assertions` the checks it made on the screen it ended on (D68).
    StepBoundary {
        at: SystemTime,
        intent: String,
        assertions: Vec<ProposedAssertion>,
    },
    /// The agent ended a turn with `finish`. After a rejected recording a later one replaces it.
    Finish(Finish),
    /// The agent's narration, shown in the UI.
    Note {
        at: SystemTime,
        text: String,
    },
    /// The human's feedback and answers.
    User {
        at: SystemTime,
        text: String,
    },
}

/// An element the agent picked: its fingerprint and the screen it was picked from, so synthesis
/// can check that a selector matches it alone (D33, D69).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Target {
    pub fingerprint: ElementFingerprint,
    /// Redacted (`Snapshot::redacting_secrets`), as the fingerprint is.
    pub screen: Snapshot,
}

impl Target {
    pub fn new(fingerprint: ElementFingerprint, screen: Snapshot) -> Self {
        Self {
            fingerprint,
            screen,
        }
    }

    /// The element `ref` of `screen`; `None` when the screen doesn't have it.
    pub fn of(r#ref: &ElementRef, screen: Snapshot) -> Option<Self> {
        let fingerprint = screen.fingerprint(r#ref)?;
        Some(Self::new(fingerprint, screen))
    }
}

/// One device tool call that acts or waits (`observe` and `screenshot` aren't recorded here).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Action {
    #[serde(with = "crate::wire::iso8601")]
    at: SystemTime,
    kind: Kind,
    /// The element acted on, as the screen showed it before the action. A `wait_for` that goes
    /// by text has one only if the text was on screen; `scroll` and `swipe` only for a
    /// container.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    target: Option<Target>,
    outcome: Outcome,
}

impl Action {
    /// Fails with `INVALID_ARGS` when a tool that acts on an element (`tap`, `long_press`,
    /// `fill`, `fill_secret`, `back`) has no target.
    pub fn new(
        at: SystemTime,
        kind: Kind,
        target: Option<Target>,
        outcome: Outcome,
    ) -> Result<Self, CrampetError> {
        if kind.needs_target() && target.is_none() {
            return Err(CrampetError::new(
                Code::InvalidArguments,
                format!("A traced `{}` needs the element it acted on", kind.tool()),
            ));
        }
        Ok(Self {
            at,
            kind,
            target,
            outcome,
        })
    }

    pub fn at(&self) -> SystemTime {
        self.at
    }

    pub fn kind(&self) -> &Kind {
        &self.kind
    }

    pub fn target(&self) -> Option<&Target> {
        self.target.as_ref()
    }

    pub fn outcome(&self) -> &Outcome {
        &self.outcome
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(from = "KindWire", into = "KindWire")]
pub enum Kind {
    Tap,
    LongPress,
    /// The text as the agent sent it: never a secret, which goes through `FillSecret`.
    Fill {
        text: String,
    },
    FillSecret {
        name: String,
    },
    Scroll {
        direction: ScrollDirection,
    },
    Swipe {
        direction: ScrollDirection,
    },
    /// iOS: a tap on the navigation bar's back button, the target.
    Back,
    HideKeyboard,
    HandleAlert {
        response: AlertResponse,
    },
    /// `waited` is how long it took until the element showed or went, or until it gave up.
    WaitFor {
        state: WaitState,
        text: Option<String>,
        waited: Duration,
    },
    /// The app quit and launched again; with `clear_state`, reinstalled first, with no data.
    Relaunch {
        clear_state: bool,
    },
}

impl Kind {
    /// The device tool's name.
    pub fn tool(&self) -> &'static str {
        match self {
            Kind::Tap => "tap",
            Kind::LongPress => "long_press",
            Kind::Fill { .. } => "fill",
            Kind::FillSecret { .. } => "fill_secret",
            Kind::Scroll { .. } => "scroll",
            Kind::Swipe { .. } => "swipe",
            Kind::Back => "back",
            Kind::HideKeyboard => "hide_keyboard",
            Kind::HandleAlert { .. } => "handle_alert",
            Kind::WaitFor { .. } => "wait_for",
            Kind::Relaunch { .. } => "relaunch",
        }
    }

    fn needs_target(&self) -> bool {
        matches!(
            self,
            Kind::Tap | Kind::LongPress | Kind::Fill { .. } | Kind::FillSecret { .. } | Kind::Back
        )
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(from = "AlertResponseWire", into = "AlertResponseWire")]
pub enum AlertResponse {
    Accept,
    Dismiss,
    Tap { button: String },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum WaitState {
    Visible,
    Gone,
}

#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(from = "OutcomeWire", into = "OutcomeWire")]
pub enum Outcome {
    /// The screen changed and settled (D9).
    Changed,
    Unchanged,
    /// A `wait_for` gave up.
    TimedOut,
    /// The tool refused or the device failed (a stale ref, `TARGET_NOT_FOUND`); redacted.
    Failed {
        message: String,
    },
}

/// What the agent passed to `finish`, with each proposed assertion's element resolved (D68).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Finish {
    #[serde(with = "crate::wire::iso8601")]
    pub at: SystemTime,
    pub summary: String,
    pub assertions: Vec<ProposedAssertion>,
}

/// A check the agent suggests ending the flow with, on an element of the final screen.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ProposedAssertion {
    /// In words; it becomes the assertion step's intent.
    pub intent: String,
    pub check: Check,
    pub target: Target,
}

#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(from = "CheckWire", into = "CheckWire")]
pub enum Check {
    Visible,
    /// The element's text is exactly this.
    Text {
        equals: String,
    },
}

// Wire mirrors: Swift's synthesized `Codable` shapes.

#[expect(
    clippy::large_enum_variant,
    reason = "the wire form of `Entry`, which isn't boxed either"
)]
#[derive(Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
enum EntryWire {
    Action {
        #[serde(rename = "_0")]
        action: Action,
    },
    StepBoundary {
        #[serde(with = "crate::wire::iso8601")]
        at: SystemTime,
        intent: String,
        // Absent in traces written before mid-journey checks, and when there are none.
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        assertions: Vec<ProposedAssertion>,
    },
    Finish {
        #[serde(rename = "_0")]
        finish: Finish,
    },
    Note {
        #[serde(with = "crate::wire::iso8601")]
        at: SystemTime,
        text: String,
    },
    User {
        #[serde(with = "crate::wire::iso8601")]
        at: SystemTime,
        text: String,
    },
}

impl From<EntryWire> for Entry {
    fn from(wire: EntryWire) -> Self {
        match wire {
            EntryWire::Action { action } => Self::Action(action),
            EntryWire::StepBoundary {
                at,
                intent,
                assertions,
            } => Self::StepBoundary {
                at,
                intent,
                assertions,
            },
            EntryWire::Finish { finish } => Self::Finish(finish),
            EntryWire::Note { at, text } => Self::Note { at, text },
            EntryWire::User { at, text } => Self::User { at, text },
        }
    }
}

impl From<Entry> for EntryWire {
    fn from(entry: Entry) -> Self {
        match entry {
            Entry::Action(action) => Self::Action { action },
            Entry::StepBoundary {
                at,
                intent,
                assertions,
            } => Self::StepBoundary {
                at,
                intent,
                assertions,
            },
            Entry::Finish(finish) => Self::Finish { finish },
            Entry::Note { at, text } => Self::Note { at, text },
            Entry::User { at, text } => Self::User { at, text },
        }
    }
}

#[derive(Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
enum KindWire {
    Tap {},
    LongPress {},
    Fill {
        text: String,
    },
    FillSecret {
        name: String,
    },
    Scroll {
        direction: ScrollDirection,
    },
    Swipe {
        direction: ScrollDirection,
    },
    Back {},
    HideKeyboard {},
    HandleAlert {
        response: AlertResponse,
    },
    WaitFor {
        state: WaitState,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        text: Option<String>,
        #[serde(with = "crate::wire::swift_duration")]
        waited: Duration,
    },
    Relaunch {
        #[serde(rename = "clearState")]
        clear_state: bool,
    },
}

impl From<KindWire> for Kind {
    fn from(wire: KindWire) -> Self {
        match wire {
            KindWire::Tap {} => Self::Tap,
            KindWire::LongPress {} => Self::LongPress,
            KindWire::Fill { text } => Self::Fill { text },
            KindWire::FillSecret { name } => Self::FillSecret { name },
            KindWire::Scroll { direction } => Self::Scroll { direction },
            KindWire::Swipe { direction } => Self::Swipe { direction },
            KindWire::Back {} => Self::Back,
            KindWire::HideKeyboard {} => Self::HideKeyboard,
            KindWire::HandleAlert { response } => Self::HandleAlert { response },
            KindWire::WaitFor {
                state,
                text,
                waited,
            } => Self::WaitFor {
                state,
                text,
                waited,
            },
            KindWire::Relaunch { clear_state } => Self::Relaunch { clear_state },
        }
    }
}

impl From<Kind> for KindWire {
    fn from(kind: Kind) -> Self {
        match kind {
            Kind::Tap => Self::Tap {},
            Kind::LongPress => Self::LongPress {},
            Kind::Fill { text } => Self::Fill { text },
            Kind::FillSecret { name } => Self::FillSecret { name },
            Kind::Scroll { direction } => Self::Scroll { direction },
            Kind::Swipe { direction } => Self::Swipe { direction },
            Kind::Back => Self::Back {},
            Kind::HideKeyboard => Self::HideKeyboard {},
            Kind::HandleAlert { response } => Self::HandleAlert { response },
            Kind::WaitFor {
                state,
                text,
                waited,
            } => Self::WaitFor {
                state,
                text,
                waited,
            },
            Kind::Relaunch { clear_state } => Self::Relaunch { clear_state },
        }
    }
}

#[derive(Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
enum AlertResponseWire {
    Accept {},
    Dismiss {},
    Tap { button: String },
}

impl From<AlertResponseWire> for AlertResponse {
    fn from(wire: AlertResponseWire) -> Self {
        match wire {
            AlertResponseWire::Accept {} => Self::Accept,
            AlertResponseWire::Dismiss {} => Self::Dismiss,
            AlertResponseWire::Tap { button } => Self::Tap { button },
        }
    }
}

impl From<AlertResponse> for AlertResponseWire {
    fn from(response: AlertResponse) -> Self {
        match response {
            AlertResponse::Accept => Self::Accept {},
            AlertResponse::Dismiss => Self::Dismiss {},
            AlertResponse::Tap { button } => Self::Tap { button },
        }
    }
}

#[derive(Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
enum OutcomeWire {
    Changed {},
    Unchanged {},
    TimedOut {},
    Failed { message: String },
}

impl From<OutcomeWire> for Outcome {
    fn from(wire: OutcomeWire) -> Self {
        match wire {
            OutcomeWire::Changed {} => Self::Changed,
            OutcomeWire::Unchanged {} => Self::Unchanged,
            OutcomeWire::TimedOut {} => Self::TimedOut,
            OutcomeWire::Failed { message } => Self::Failed { message },
        }
    }
}

impl From<Outcome> for OutcomeWire {
    fn from(outcome: Outcome) -> Self {
        match outcome {
            Outcome::Changed => Self::Changed {},
            Outcome::Unchanged => Self::Unchanged {},
            Outcome::TimedOut => Self::TimedOut {},
            Outcome::Failed { message } => Self::Failed { message },
        }
    }
}

#[derive(Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
enum CheckWire {
    Visible {},
    Text { equals: String },
}

impl From<CheckWire> for Check {
    fn from(wire: CheckWire) -> Self {
        match wire {
            CheckWire::Visible {} => Self::Visible,
            CheckWire::Text { equals } => Self::Text { equals },
        }
    }
}

impl From<Check> for CheckWire {
    fn from(check: Check) -> Self {
        match check {
            Check::Visible => Self::Visible {},
            Check::Text { equals } => Self::Text { equals },
        }
    }
}
