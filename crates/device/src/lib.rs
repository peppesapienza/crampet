//! The Device context (supporting): the platform-neutral UI model, the `DeviceLifecycle` and
//! `UiDriver` ports and `DeviceSession`. No simctl, adb or HTTP here; those are adapters. See
//! docs/05-device-layer.md.
//!
//! The serde shapes are the session files' (sorted keys, ISO 8601 dates), as the Swift build
//! wrote them, and the agent view's text is a contract, character for character (13 §2).
//!
//! Ports are `async_trait` traits, so they can be held as `Arc<dyn Trait>` (13 §5).

pub mod elements;
mod interaction;
mod lifecycle;
mod screen_frames;
mod session;
pub mod trace;
pub mod wire;

pub use elements::agent_view::{self, AgentView};
pub use elements::{Ancestor, ElementFingerprint, ElementNode, ElementRef, Snapshot, Traits};
pub use interaction::{
    ActionOutcome, AlertAction, AppState, DeviceAlert, DeviceButton, DeviceFrame, DriverAddress,
    DriverLauncher, ElementAction, ElementQuery, ElementTarget, Interruption, LaunchedDriver,
    Method, UiDriver, UiDriverHealth,
};
pub use lifecycle::{
    Appearance, BatteryState, BootedDevice, CrashReport, DeviceClaim, DeviceId, DeviceInfo,
    DeviceLifecycle, DeviceLocale, DeviceRecording, DeviceSettings, DeviceSpec, DeviceState,
    HeldDevices, LogLevel, LogLine, OsVersion, StatusBar,
};
pub use screen_frames::{Frames, ScreenFrames};
pub use session::{
    ActionReport, AlertCheck, Committed, DeviceSession, ElementCheck, ScrollDirection,
    SessionTiming, Settling, SnapshotCheck, WaitReport,
};
pub use trace::InteractionTrace;

/// Re-exported for implementors of the ports.
pub use async_trait::async_trait;
