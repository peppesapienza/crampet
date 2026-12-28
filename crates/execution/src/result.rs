//! What a run reports: each step's result, the flow's, and where it stopped. The serde shapes are
//! Swift's `Codable` ones (13 §2): the event log and the index hold them.

use std::fmt;
use std::time::Duration;

use crampet_device::{AppState, CrashReport, DeviceAlert, Snapshot};
use crampet_flows::StepId;
use crampet_primitives::wire::swift_duration;
use crampet_primitives::{CrampetError, FlowId, SecretRedaction};
use serde::{Deserialize, Deserializer, Serialize, Serializer};

use crate::base64;

/// Where a step is in a run: its id, after the ids of the `runFlow` steps that called its flow
/// (`s1/s3` is step `s3` of the flow that step `s1` called). Empty for the top-level flow's
/// preconditions. The raw value, and the encoding, is the ids joined by `/`, as the event log and
/// the index spell it.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Default)]
pub struct StepPath {
    pub ids: Vec<StepId>,
}

impl StepPath {
    pub const PRECONDITIONS: StepPath = StepPath { ids: Vec::new() };

    pub fn new(ids: Vec<StepId>) -> Self {
        Self { ids }
    }

    /// `s1/s3`; empty parts are dropped, so `""` is the preconditions.
    pub fn from_raw(raw: &str) -> Self {
        Self::new(
            raw.split('/')
                .filter(|id| !id.is_empty())
                .map(StepId::from)
                .collect(),
        )
    }

    pub fn raw_value(&self) -> String {
        self.joined("/")
    }

    pub fn is_preconditions(&self) -> bool {
        self.ids.is_empty()
    }

    #[must_use]
    pub(crate) fn appending(&self, id: &StepId) -> StepPath {
        let mut ids = self.ids.clone();
        ids.push(id.clone());
        StepPath::new(ids)
    }

    pub(crate) fn joined(&self, separator: &str) -> String {
        self.ids
            .iter()
            .map(StepId::as_str)
            .collect::<Vec<_>>()
            .join(separator)
    }
}

/// `s1/s3`, or `preconditions`.
impl fmt::Display for StepPath {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        if self.ids.is_empty() {
            f.write_str("preconditions")
        } else {
            f.write_str(&self.raw_value())
        }
    }
}

impl Serialize for StepPath {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_str(&self.raw_value())
    }
}

impl<'de> Deserialize<'de> for StepPath {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        Ok(Self::from_raw(&String::deserialize(deserializer)?))
    }
}

/// What one step did. A `runFlow` step's result follows those of the called flow's steps.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct StepResult {
    pub path: StepPath,
    #[serde(rename = "flowID")]
    pub flow_id: FlowId,
    pub status: StepStatus,
    #[serde(with = "swift_duration")]
    pub duration: Duration,
    pub warnings: Vec<StepWarning>,
    /// Why it failed or was skipped.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub error: Option<CrampetError>,
    /// The screen after the step (D26); `None` for a `runFlow` step, whose steps have their own.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub snapshot: Option<Snapshot>,
    /// PNG of the screen after the step, when the run takes one every step (D26).
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        with = "base64::optional"
    )]
    pub screenshot: Option<Vec<u8>>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum StepStatus {
    Passed,
    Failed,
    /// An `optional` step whose element didn't show in time.
    Skipped,
}

/// Something worth knowing about a step that passed. Encoded as Swift's `Codable` encodes the
/// enum: `{"selectorDrift":{"fallback":0}}`, `{"noEffect":{}}`.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(from = "StepWarningWire", into = "StepWarningWire")]
pub enum StepWarning {
    /// The selector didn't match but this fallback did: an early sign of drift.
    SelectorDrift { fallback: usize },
    /// The step acted, but nothing visible changed.
    NoEffect,
    /// A known OS prompt showed while the step waited, and this button answered it (D15).
    Interruption { alert: DeviceAlert, pressed: String },
}

#[derive(Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
enum StepWarningWire {
    SelectorDrift { fallback: usize },
    NoEffect {},
    Interruption { alert: DeviceAlert, pressed: String },
}

impl From<StepWarningWire> for StepWarning {
    fn from(wire: StepWarningWire) -> Self {
        match wire {
            StepWarningWire::SelectorDrift { fallback } => Self::SelectorDrift { fallback },
            StepWarningWire::NoEffect {} => Self::NoEffect,
            StepWarningWire::Interruption { alert, pressed } => {
                Self::Interruption { alert, pressed }
            }
        }
    }
}

impl From<StepWarning> for StepWarningWire {
    fn from(warning: StepWarning) -> Self {
        match warning {
            StepWarning::SelectorDrift { fallback } => Self::SelectorDrift { fallback },
            StepWarning::NoEffect => Self::NoEffect {},
            StepWarning::Interruption { alert, pressed } => Self::Interruption { alert, pressed },
        }
    }
}

impl StepWarning {
    /// With secrets' values shown as `${secrets.NAME}` in the texts of an answered alert.
    #[must_use]
    pub fn redacting(&self, redaction: &SecretRedaction) -> StepWarning {
        match self {
            StepWarning::Interruption { alert, pressed } => StepWarning::Interruption {
                alert: alert.redacting(redaction),
                pressed: redaction.redacting(pressed),
            },
            StepWarning::SelectorDrift { .. } | StepWarning::NoEffect => self.clone(),
        }
    }
}

/// One flow's run on one device: its steps and, when it didn't pass, where and why.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RunResult {
    #[serde(rename = "flowID")]
    pub flow_id: FlowId,
    pub status: RunResultStatus,
    #[serde(with = "swift_duration")]
    pub duration: Duration,
    pub steps: Vec<StepResult>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub divergence: Option<Divergence>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum RunResultStatus {
    Passed,
    /// A step found the app not as the flow expects: the app or the flow may be wrong.
    Failed,
    /// The run couldn't go on (the device, the driver, the launch): says nothing about the app.
    Error,
    /// Passed on a retry, after failing (D85): the last attempt's result.
    Flaky,
}

impl RunResultStatus {
    /// Whether the flow got to its end with every step as it expects, the first time or not.
    pub fn has_passed(self) -> bool {
        matches!(self, Self::Passed | Self::Flaky)
    }
}

/// The step a run stopped at, with the evidence triage and healing start from
/// (docs/07-healing.md, Pipeline).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Divergence {
    pub path: StepPath,
    #[serde(rename = "flowID")]
    pub flow_id: FlowId,
    /// What the step is for; the flow's intent for a failure in its preconditions.
    pub intent: String,
    pub error: CrampetError,
    /// The screen it stopped on, when one could be taken.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub snapshot: Option<Snapshot>,
    /// PNG of that screen, when one could be taken.
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        with = "base64::optional"
    )]
    pub screenshot: Option<Vec<u8>>,
    /// The app's state when the run stopped, when the driver could tell.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub app_state: Option<AppState>,
    /// The app's crash report, when it wasn't running and one was written.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub crash: Option<CrashReport>,
}

/// What a run reports as it goes, for the session's event log and progress output.
#[derive(Debug, Clone, PartialEq)]
pub enum RunEvent {
    StepStarted {
        path: StepPath,
        flow_id: FlowId,
        intent: String,
    },
    StepFinished(Box<StepResult>),
}

impl RunResult {
    /// Every flow that ran: this one, then the flows it called in the order they first ran.
    pub fn flows_that_ran(&self) -> Vec<FlowId> {
        let mut flows = vec![self.flow_id.clone()];
        for step in &self.steps {
            if !flows.contains(&step.flow_id) {
                flows.push(step.flow_id.clone());
            }
        }
        flows
    }
}
