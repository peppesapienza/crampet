//! `CrampetError` and its closed set of codes.

use std::error::Error;
use std::fmt;
use std::hash::{Hash, Hasher};
use std::panic::Location;
use std::sync::Arc;

use serde::{Deserialize, Serialize};

use crate::keyword::keywords;

/// Every error Crampet reports: a code from a closed set, a message, and a hint when there is
/// something to do about it. Encodes as `{"code":"…","message":"…","hint":"…"}`, without `hint`
/// when there is none.
///
/// Where in the code it was made (`#[track_caller]`) and the error it was made from, its
/// `source()`, are for logs: `{error:#}` shows them. Neither is encoded or compared.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CrampetError {
    pub code: Code,
    pub message: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub hint: Option<String>,
    #[serde(skip)]
    pub(crate) source: Option<Arc<dyn Error + Send + Sync>>,
    /// `None` once decoded: a stored error's origin is in another process.
    #[serde(skip)]
    pub(crate) location: Option<&'static Location<'static>>,
}

impl PartialEq for CrampetError {
    fn eq(&self, other: &Self) -> bool {
        (self.code, &self.message, &self.hint) == (other.code, &other.message, &other.hint)
    }
}

impl Eq for CrampetError {}

impl Hash for CrampetError {
    fn hash<H: Hasher>(&self, state: &mut H) {
        (self.code, &self.message, &self.hint).hash(state);
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum Code {
    ProjectUnsupported,
    BuildFailed,
    DeviceUnavailable,
    DriverUnavailable,
    DriverStartFailed,
    DriverProtocolMismatch,
    DeviceNotFound,
    ToolchainMissing,
    ProcessFailed,
    FlowInvalid,
    /// A project file can't be read: `crampet.yaml` (an unknown key, a value of the wrong kind,
    /// D17) or an environment's `.crampet/env/<name>.env` (a line that isn't `NAME=value`, or a
    /// name the environment doesn't declare).
    ConfigInvalid,
    SelectorNotFound,
    AmbiguousSelector,
    TargetNotFound,
    /// An assertion step found the element, but not as the flow expects (text, still showing).
    AssertionFailed,
    TargetAmbiguous,
    TargetMoved,
    TargetNotHittable,
    AppNotRunning,
    NotFocused,
    KeyboardNotReady,
    AlertNotFound,
    XctestException,
    BudgetExceeded,
    /// An agent's action on a `dangerousLabels` element, refused until the user confirms it.
    ConfirmationRequired,
    AgentBackendUnavailable,
    /// An agent answered, but not with what its role needs (a plan that breaks the plan's rules).
    AgentOutputInvalid,
    SecretNotFound,
    /// Crampet's own store (`crampet.sqlite`) couldn't be read or written.
    StorageFailed,
    Timeout,
    #[serde(rename = "INVALID_ARGS")]
    InvalidArguments,
    Unsupported,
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
    #[track_caller]
    pub fn new(code: Code, message: impl Into<String>) -> Self {
        Self {
            code,
            message: message.into(),
            hint: None,
            source: None,
            location: Some(Location::caller()),
        }
    }

    /// One with a hint only when there is one, as it's decoded from a store.
    #[track_caller]
    pub fn with_optional_hint(
        code: Code,
        message: impl Into<String>,
        hint: Option<String>,
    ) -> Self {
        Self {
            hint,
            ..Self::new(code, message)
        }
    }

    #[must_use]
    pub fn with_hint(mut self, hint: impl Into<String>) -> Self {
        self.hint = Some(hint.into());
        self
    }

    /// Keeps `source` as the cause, for logs: the message should already say what went wrong.
    #[must_use]
    pub fn with_source(mut self, source: impl Into<Box<dyn Error + Send + Sync>>) -> Self {
        self.source = Some(Arc::from(source.into()));
        self
    }

    /// `error` itself when it's a `CrampetError`, else one with `code` and its description.
    /// Cancellation is a dropped future, never an error to wrap (13 §5).
    #[track_caller]
    pub fn wrapping(error: impl Into<Box<dyn Error + Send + Sync>>, code: Code) -> Self {
        match error.into().downcast::<CrampetError>() {
            Ok(error) => *error,
            Err(other) => Self::new(code, other.to_string()).with_source(other),
        }
    }

    /// Where in Crampet's code it was made, if it was made in this process.
    pub fn location(&self) -> Option<&'static Location<'static>> {
        self.location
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

/// `CODE: message (hint: …)`. The alternate form, `{:#}`, for logs, adds where it was made and,
/// a line each, the chain of causes under it, with where each Crampet one was made.
impl fmt::Display for CrampetError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}: {}", self.code, self.message)?;
        if let Some(hint) = &self.hint {
            write!(f, " (hint: {hint})")?;
        }
        if !f.alternate() {
            return Ok(());
        }
        self.write_location(f)?;
        let mut cause = self.source();
        while let Some(error) = cause {
            match error.downcast_ref::<CrampetError>() {
                Some(crampet) => {
                    write!(f, "\n  caused by: {crampet}")?;
                    crampet.write_location(f)?;
                }
                None => write!(f, "\n  caused by: {error}")?,
            }
            cause = error.source();
        }
        Ok(())
    }
}

impl CrampetError {
    fn write_location(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self.location {
            Some(location) => write!(f, " [at {location}]"),
            None => Ok(()),
        }
    }
}

impl Error for CrampetError {
    fn source(&self) -> Option<&(dyn Error + 'static)> {
        self.source
            .as_deref()
            .map(|source| source as &(dyn Error + 'static))
    }
}
