//! Health, app state, snapshot request, alerts, buttons and screenshots (`SystemSurfaces.swift`).

use crampet_primitives::Platform;
use serde::{Deserialize, Serialize};

use crate::base64;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct HealthInfo {
    pub protocol_version: i64,
    pub driver_version: String,
    pub platform: Platform,
    pub os_version: String,
    pub device_name: String,
    pub uptime_ms: i64,
    /// Paths of the commands this driver handles, sorted. Anything else answers 404
    /// `UNKNOWN_COMMAND`.
    pub supported_commands: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AppPayload {
    pub app_id: String,
}

impl AppPayload {
    pub fn new(app_id: impl Into<String>) -> Self {
        Self {
            app_id: app_id.into(),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AppStatus {
    pub app_id: String,
    pub state: AppState,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum AppState {
    Unknown,
    NotRunning,
    Background,
    Foreground,
}

#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SnapshotPayload {
    pub app_id: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub max_depth: Option<i64>,
    pub include_system_surfaces: bool,
}

impl SnapshotPayload {
    /// With Swift's defaults: no depth limit, system surfaces included.
    pub fn new(app_id: impl Into<String>) -> Self {
        Self {
            app_id: app_id.into(),
            max_depth: None,
            include_system_surfaces: true,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AlertPayload {
    pub action: AlertAction,
    /// Also look for alert-style prompts inside this app (alerts, and sheets such as the system's
    /// "Save Password?"); without it, only system (`SpringBoard`) alerts count.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub app_id: Option<String>,
    pub timeout_ms: i64,
}

impl AlertPayload {
    /// With Swift's defaults: system alerts only, 2 s.
    pub fn new(action: AlertAction) -> Self {
        Self {
            action,
            app_id: None,
            timeout_ms: 2000,
        }
    }
}

/// `{"get":{}}`, `{"tapButton":{"label":…}}`: see `act`'s note on Swift's enum shape.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum AlertAction {
    Get {},
    Accept {},
    Dismiss {},
    TapButton { label: String },
}

#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct AlertResult {
    /// The alert as it was before acting on it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub alert: Option<Alert>,
}

#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct Alert {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub title: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub message: Option<String>,
    pub buttons: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct ButtonPayload {
    pub button: Button,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Button {
    Home,
    Back,
    VolumeUp,
    VolumeDown,
}

/// A PNG in JSON: Swift's `Data` is base64 on the wire.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct ScreenshotResult {
    #[serde(with = "base64")]
    pub png: Vec<u8>,
}
