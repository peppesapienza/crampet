//! `CrampetError` and its closed set of codes.

use std::error::Error;
use std::fmt;

use serde::{Deserialize, Serialize};

use crate::keyword::keywords;

/// Every error Crampet reports: a code from a closed set, a message, and a hint when there is
/// something to do about it. Encodes as `{"code":"…","message":"…","hint":"…"}`, without `hint`
/// when there is none.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct CrampetError {
    pub code: Code,
    pub message: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub hint: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum Code {
    #[serde(rename = "PROJECT_UNSUPPORTED")]
    ProjectUnsupported,
    #[serde(rename = "BUILD_FAILED")]
    BuildFailed,
    #[serde(rename = "DEVICE_UNAVAILABLE")]
    DeviceUnavailable,
    #[serde(rename = "DRIVER_UNAVAILABLE")]
    DriverUnavailable,
    #[serde(rename = "DRIVER_START_FAILED")]
    DriverStartFailed,
    #[serde(rename = "DRIVER_PROTOCOL_MISMATCH")]
    DriverProtocolMismatch,
    #[serde(rename = "DEVICE_NOT_FOUND")]
    DeviceNotFound,
    #[serde(rename = "TOOLCHAIN_MISSING")]
    ToolchainMissing,
    #[serde(rename = "PROCESS_FAILED")]
    ProcessFailed,
    #[serde(rename = "FLOW_INVALID")]
    FlowInvalid,
    /// A project file can't be read: `crampet.yaml` (an unknown key, a value of the wrong kind,
    /// D17) or an environment's `.crampet/env/<name>.env` (a line that isn't `NAME=value`, or a
    /// name the environment doesn't declare).
    #[serde(rename = "CONFIG_INVALID")]
    ConfigInvalid,
    #[serde(rename = "SELECTOR_NOT_FOUND")]
    SelectorNotFound,
    #[serde(rename = "AMBIGUOUS_SELECTOR")]
    AmbiguousSelector,
    #[serde(rename = "TARGET_NOT_FOUND")]
    TargetNotFound,
    /// An assertion step found the element, but not as the flow expects (text, still showing).
    #[serde(rename = "ASSERTION_FAILED")]
    AssertionFailed,
    #[serde(rename = "TARGET_AMBIGUOUS")]
    TargetAmbiguous,
    #[serde(rename = "TARGET_MOVED")]
    TargetMoved,
    #[serde(rename = "TARGET_NOT_HITTABLE")]
    TargetNotHittable,
    #[serde(rename = "APP_NOT_RUNNING")]
    AppNotRunning,
    #[serde(rename = "NOT_FOCUSED")]
    NotFocused,
    #[serde(rename = "KEYBOARD_NOT_READY")]
    KeyboardNotReady,
    #[serde(rename = "ALERT_NOT_FOUND")]
    AlertNotFound,
    #[serde(rename = "XCTEST_EXCEPTION")]
    XctestException,
    #[serde(rename = "BUDGET_EXCEEDED")]
    BudgetExceeded,
    /// An agent's action on a `dangerousLabels` element, refused until the user confirms it.
    #[serde(rename = "CONFIRMATION_REQUIRED")]
    ConfirmationRequired,
    #[serde(rename = "AGENT_BACKEND_UNAVAILABLE")]
    AgentBackendUnavailable,
    /// An agent answered, but not with what its role needs (a plan that breaks the plan's rules).
    #[serde(rename = "AGENT_OUTPUT_INVALID")]
    AgentOutputInvalid,
    #[serde(rename = "SECRET_NOT_FOUND")]
    SecretNotFound,
    /// Crampet's own store (`crampet.sqlite`) couldn't be read or written.
    #[serde(rename = "STORAGE_FAILED")]
    StorageFailed,
    #[serde(rename = "TIMEOUT")]
    Timeout,
    #[serde(rename = "INVALID_ARGS")]
    InvalidArguments,
    #[serde(rename = "UNSUPPORTED")]
    Unsupported,
    #[serde(rename = "INTERNAL")]
    Internal,
}

keywords!(Code {
    ProjectUnsupported => "PROJECT_UNSUPPORTED",
    BuildFailed => "BUILD_FAILED",
    DeviceUnavailable => "DEVICE_UNAVAILABLE",
    DriverUnavailable => "DRIVER_UNAVAILABLE",
    DriverStartFailed => "DRIVER_START_FAILED",
    DriverProtocolMismatch => "DRIVER_PROTOCOL_MISMATCH",
    DeviceNotFound => "DEVICE_NOT_FOUND",
    ToolchainMissing => "TOOLCHAIN_MISSING",
    ProcessFailed => "PROCESS_FAILED",
    FlowInvalid => "FLOW_INVALID",
    ConfigInvalid => "CONFIG_INVALID",
    SelectorNotFound => "SELECTOR_NOT_FOUND",
    AmbiguousSelector => "AMBIGUOUS_SELECTOR",
    TargetNotFound => "TARGET_NOT_FOUND",
    AssertionFailed => "ASSERTION_FAILED",
    TargetAmbiguous => "TARGET_AMBIGUOUS",
    TargetMoved => "TARGET_MOVED",
    TargetNotHittable => "TARGET_NOT_HITTABLE",
    AppNotRunning => "APP_NOT_RUNNING",
    NotFocused => "NOT_FOCUSED",
    KeyboardNotReady => "KEYBOARD_NOT_READY",
    AlertNotFound => "ALERT_NOT_FOUND",
    XctestException => "XCTEST_EXCEPTION",
    BudgetExceeded => "BUDGET_EXCEEDED",
    ConfirmationRequired => "CONFIRMATION_REQUIRED",
    AgentBackendUnavailable => "AGENT_BACKEND_UNAVAILABLE",
    AgentOutputInvalid => "AGENT_OUTPUT_INVALID",
    SecretNotFound => "SECRET_NOT_FOUND",
    StorageFailed => "STORAGE_FAILED",
    Timeout => "TIMEOUT",
    InvalidArguments => "INVALID_ARGS",
    Unsupported => "UNSUPPORTED",
    Internal => "INTERNAL",
});

impl fmt::Display for Code {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(crate::Keyword::as_str(*self))
    }
}

impl CrampetError {
    pub fn new(code: Code, message: impl Into<String>) -> Self {
        Self {
            code,
            message: message.into(),
            hint: None,
        }
    }

    #[must_use]
    pub fn with_hint(mut self, hint: impl Into<String>) -> Self {
        self.hint = Some(hint.into());
        self
    }

    /// `error` itself when it's a `CrampetError`, else one with `code` and its description.
    /// Cancellation is a dropped future, never an error to wrap (13 §5).
    pub fn wrapping(error: impl Into<Box<dyn Error + Send + Sync>>, code: Code) -> Self {
        match error.into().downcast::<CrampetError>() {
            Ok(error) => *error,
            Err(other) => Self::new(code, other.to_string()),
        }
    }

    /// `TARGET_NOT_FOUND: Nothing on screen matches …`, without the hint.
    pub fn line(&self) -> String {
        format!("{}: {}", self.code, self.message)
    }

    /// `line`, then `hint: …` as a line of its own: for a report with room for the hint.
    pub fn lines(&self) -> Vec<String> {
        let mut lines = vec![self.line()];
        lines.extend(self.hint.iter().map(|hint| format!("hint: {hint}")));
        lines
    }
}

/// `CODE: message (hint: …)`.
impl fmt::Display for CrampetError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}: {}", self.code, self.message)?;
        if let Some(hint) = &self.hint {
            write!(f, " (hint: {hint})")?;
        }
        Ok(())
    }
}

impl Error for CrampetError {}
