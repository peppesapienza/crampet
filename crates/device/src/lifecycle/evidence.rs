use std::path::PathBuf;
use std::time::SystemTime;

use serde::{Deserialize, Serialize};

/// One line of an app's log, as the platform's logging system recorded it.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LogLine {
    #[serde(with = "crate::wire::iso8601")]
    pub date: SystemTime,
    pub level: LogLevel,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub subsystem: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub category: Option<String>,
    pub message: String,
    /// Logged by the platform's own frameworks inside the app's process (`UIKit`, networking…),
    /// not by the app's code.
    pub is_system: bool,
}

/// Ordered from `Debug` to `Fault`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum LogLevel {
    Debug,
    Info,
    /// The default level (`os_log`'s `default`, Android's `I`/`W` mapped by the adapter).
    Notice,
    Error,
    Fault,
}

/// A crash of the app under test, as the platform reported it.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CrashReport {
    /// The full report, kept as evidence. Encoded as a `file://` URL, as Swift's `URL` is.
    #[serde(with = "crate::wire::file_url")]
    pub file: PathBuf,
    #[serde(rename = "appID")]
    pub app_id: String,
    #[serde(with = "crate::wire::iso8601")]
    pub date: SystemTime,
    /// e.g. `EXC_BREAKPOINT (SIGTRAP)`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub exception: Option<String>,
    /// Why it stopped: the runtime's message (`Fatal error: …`) when the report has one,
    /// otherwise the termination reason (`Trace/BPT trap: 5`). iOS simulator reports never have
    /// the message: Swift writes it to the app's log (`app_logs`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reason: Option<String>,
    /// The top of the crashed thread, innermost first: `symbol (image)`.
    pub frames: Vec<String>,
}
