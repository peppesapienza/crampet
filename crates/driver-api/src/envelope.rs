//! The request and response envelopes and the protocol's errors (`DriverCommand.swift`).

use std::fmt;

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum HttpMethod {
    #[serde(rename = "GET")]
    Get,
    #[serde(rename = "POST")]
    Post,
}

/// The body of every request: `{ "payload": … }`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct DriverRequest<P> {
    pub payload: P,
}

impl<P> DriverRequest<P> {
    pub fn new(payload: P) -> Self {
        Self { payload }
    }
}

/// `{ "ok": true, "data": … }` or `{ "ok": false, "error": … }`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct DriverResponse<R> {
    pub ok: bool,
    #[serde(default = "Option::default", skip_serializing_if = "Option::is_none")]
    pub data: Option<R>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub error: Option<DriverError>,
}

impl<R> DriverResponse<R> {
    pub fn success(data: R) -> Self {
        Self {
            ok: true,
            data: Some(data),
            error: None,
        }
    }

    pub fn failure(error: DriverError) -> Self {
        Self {
            ok: false,
            data: None,
            error: Some(error),
        }
    }

    /// The data, or the error; `PROTOCOL_MISMATCH` when it has neither.
    pub fn get(self) -> Result<R, DriverError> {
        match (self.ok, self.data, self.error) {
            (true, Some(data), _) => Ok(data),
            (_, _, Some(error)) => Err(error),
            _ => Err(DriverError::new(
                DriverErrorCode::ProtocolMismatch,
                "Response has neither data nor error",
            )),
        }
    }
}

/// No payload or result: `{}` on the wire.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct EmptyPayload {}

/// Kept apart from `CrampetError` so the protocol depends on nothing of the host's; the device
/// adapter maps one to the other (docs/08-interfaces.md §1).
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct DriverError {
    pub code: DriverErrorCode,
    pub message: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub hint: Option<String>,
}

impl DriverError {
    pub fn new(code: DriverErrorCode, message: impl Into<String>) -> Self {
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
}

impl fmt::Display for DriverError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}: {}", self.code.as_str(), self.message)?;
        if let Some(hint) = &self.hint {
            write!(f, " ({hint})")?;
        }
        Ok(())
    }
}

impl std::error::Error for DriverError {}

/// A closed set the protocol owns: an unknown code fails decoding, as in Swift.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum DriverErrorCode {
    AppNotRunning,
    TargetNotFound,
    TargetAmbiguous,
    TargetMoved,
    TargetNotHittable,
    NotFocused,
    KeyboardNotReady,
    AlertNotFound,
    XctestException,
    Timeout,
    #[serde(rename = "INVALID_ARGS")]
    InvalidArguments,
    Unsupported,
    Unauthorized,
    UnknownCommand,
    ProtocolMismatch,
    Internal,
}

impl DriverErrorCode {
    /// In declaration order, as Swift's `allCases`.
    pub const ALL: [Self; 16] = [
        Self::AppNotRunning,
        Self::TargetNotFound,
        Self::TargetAmbiguous,
        Self::TargetMoved,
        Self::TargetNotHittable,
        Self::NotFocused,
        Self::KeyboardNotReady,
        Self::AlertNotFound,
        Self::XctestException,
        Self::Timeout,
        Self::InvalidArguments,
        Self::Unsupported,
        Self::Unauthorized,
        Self::UnknownCommand,
        Self::ProtocolMismatch,
        Self::Internal,
    ];

    pub fn as_str(self) -> &'static str {
        match self {
            Self::AppNotRunning => "APP_NOT_RUNNING",
            Self::TargetNotFound => "TARGET_NOT_FOUND",
            Self::TargetAmbiguous => "TARGET_AMBIGUOUS",
            Self::TargetMoved => "TARGET_MOVED",
            Self::TargetNotHittable => "TARGET_NOT_HITTABLE",
            Self::NotFocused => "NOT_FOCUSED",
            Self::KeyboardNotReady => "KEYBOARD_NOT_READY",
            Self::AlertNotFound => "ALERT_NOT_FOUND",
            Self::XctestException => "XCTEST_EXCEPTION",
            Self::Timeout => "TIMEOUT",
            Self::InvalidArguments => "INVALID_ARGS",
            Self::Unsupported => "UNSUPPORTED",
            Self::Unauthorized => "UNAUTHORIZED",
            Self::UnknownCommand => "UNKNOWN_COMMAND",
            Self::ProtocolMismatch => "PROTOCOL_MISMATCH",
            Self::Internal => "INTERNAL",
        }
    }
}

/// Launch-time environment the host passes to the driver, with xcodebuild's `TEST_RUNNER_` prefix,
/// which it strips before the test runner sees them.
pub mod environment {
    /// The loopback port the driver serves on.
    pub const PORT: &str = "CRAMPET_DRIVER_PORT";
    /// The bearer token every request must carry in `Authorization`.
    pub const TOKEN: &str = "CRAMPET_DRIVER_TOKEN";
}
