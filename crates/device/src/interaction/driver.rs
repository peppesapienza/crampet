use std::fmt;
use std::time::{Duration, SystemTime};

use async_trait::async_trait;
use crampet_primitives::error::Code;
use crampet_primitives::{CrampetError, Point, Size};
use serde::{Deserialize, Serialize};

use crate::{ActionOutcome, AlertAction, DeviceAlert, ElementAction, ElementTarget, Snapshot};

/// Where an app is in its lifecycle, as the UI driver sees it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum AppState {
    NotRunning,
    /// Running, but not on screen (including suspended).
    Background,
    Foreground,
    /// The platform didn't say.
    Unknown,
}

impl AppState {
    pub fn as_str(self) -> &'static str {
        match self {
            AppState::NotRunning => "notRunning",
            AppState::Background => "background",
            AppState::Foreground => "foreground",
            AppState::Unknown => "unknown",
        }
    }
}

impl fmt::Display for AppState {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

/// A hardware or system button a `UIDriver` can press.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum DeviceButton {
    /// Leaves the app for the home screen; the app goes to the background.
    Home,
    /// Android's back button. iOS has none.
    Back,
}

impl DeviceButton {
    pub const ALL: [DeviceButton; 2] = [DeviceButton::Home, DeviceButton::Back];
}

/// One picture of a device's screen, for a live mirror (D62).
#[derive(Debug, Clone, PartialEq)]
pub struct DeviceFrame {
    pub jpeg: Vec<u8>,
    /// In pixels, after scaling.
    pub size: Size,
    pub captured_at: SystemTime,
}

/// What a `UIDriver` reports when it answers `health`.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct UIDriverHealth {
    pub driver_version: String,
    /// The device's OS version as the driver reads it, e.g. `27.0`.
    pub os_version: String,
    /// The device's name as the driver reads it, e.g. `iPhone 17`.
    pub device_name: String,
    /// Time since the driver started; shorter than before means it restarted.
    #[serde(with = "crate::wire::swift_duration")]
    pub uptime: Duration,
}

/// Drives an app's UI from inside the device (iOS: `CrampetDriver` over HTTP); `DeviceSession`
/// builds on it. Everything outside the UI is `DeviceLifecycle`'s.
///
/// Errors are `CrampetError`s. App ids are platform app identifiers (a bundle id on iOS).
#[async_trait]
pub trait UIDriver: Send + Sync {
    /// Whether the driver answers, and what it runs on. Fails with `DRIVER_UNAVAILABLE` (or
    /// `TIMEOUT`) when it doesn't answer, and `DRIVER_PROTOCOL_MISMATCH` when it speaks another
    /// protocol.
    async fn health(&self) -> Result<UIDriverHealth, CrampetError>;

    /// Whether the app runs, and in the foreground. A launch returns before the driver sees the
    /// app in the foreground, so callers poll this after launching.
    async fn app_state(&self, app_id: &str) -> Result<AppState, CrampetError>;

    /// Brings a running app to the foreground (launching it when it isn't running) and returns
    /// its state afterwards.
    async fn activate(&self, app_id: &str) -> Result<AppState, CrampetError>;

    /// The app's screen, normalised. Its refs are only unique within the snapshot;
    /// `DeviceSession` renumbers them for the session. Without `including_system_surfaces` the
    /// driver doesn't look for them (20–50 ms of a snapshot on iOS) and `system` is empty,
    /// whatever shows.
    async fn snapshot(
        &self,
        app_id: &str,
        generation: u64,
        including_system_surfaces: bool,
    ) -> Result<Snapshot, CrampetError>;

    /// Re-resolves `target` by identity *now* and acts on it. Fails with `TARGET_NOT_FOUND`,
    /// `TARGET_AMBIGUOUS`, `TARGET_MOVED` or `TARGET_NOT_HITTABLE` rather than guess,
    /// `NOT_FOCUSED` when the target doesn't take keyboard focus (text never goes into another
    /// field), and `APP_NOT_RUNNING` unless the app is in the foreground.
    async fn act(
        &self,
        action: &ElementAction,
        target: &ElementTarget,
        app_id: &str,
        timeout: Duration,
    ) -> Result<ActionOutcome, CrampetError>;

    /// A raw drag in screen coordinates, for gestures with no element (pull to refresh,
    /// dismissing a sheet). Never aimed at an element from a snapshot: element actions go
    /// through `act`.
    async fn swipe(&self, start: Point, end: Point, duration: Duration)
    -> Result<(), CrampetError>;

    /// The alert-style prompt showing (a system prompt such as a permission request first, then
    /// an alert or sheet of the app), waiting up to `timeout` for one to appear; `None` when none
    /// does.
    async fn alert(
        &self,
        app_id: &str,
        timeout: Duration,
    ) -> Result<Option<DeviceAlert>, CrampetError>;

    /// Answers the alert-style prompt showing (waiting up to `timeout` for one) and returns it as
    /// it was before. Fails with `ALERT_NOT_FOUND` when none shows, and `TARGET_NOT_FOUND` when
    /// it has no such button.
    async fn handle_alert(
        &self,
        action: &AlertAction,
        app_id: &str,
        timeout: Duration,
    ) -> Result<DeviceAlert, CrampetError>;

    /// Fails with `UNSUPPORTED` for a button this platform or device doesn't have (back on iOS).
    async fn press_button(&self, button: DeviceButton) -> Result<(), CrampetError>;

    /// Dismisses the keyboard with a button that only does that; `UNSUPPORTED` when there's
    /// none. Does nothing when no keyboard shows; `KEYBOARD_NOT_READY` when it stays minimized
    /// (D53).
    async fn hide_keyboard(&self, app_id: &str) -> Result<(), CrampetError>;

    /// One picture of the screen, `scale` of its pixels (in (0, 1]). Only for `ScreenFrames`,
    /// which polls it; a driver that can't mirror the screen fails with `UNSUPPORTED`.
    async fn screen_frame(&self, scale: f64) -> Result<DeviceFrame, CrampetError> {
        let _ = scale;
        Err(CrampetError::new(
            Code::Unsupported,
            "This driver can't mirror the screen",
        ))
    }

    /// The app's screen with its system surfaces.
    async fn full_snapshot(&self, app_id: &str, generation: u64) -> Result<Snapshot, CrampetError> {
        self.snapshot(app_id, generation, true).await
    }
}
