//! The Device context (supporting): the platform-neutral UI model, the `DeviceLifecycle` and
//! `UIDriver` ports and `DeviceSession`. No simctl, adb or HTTP here; those are adapters. See
//! docs/05-device-layer.md.
//!
//! Ported from `packages/core/Sources/Device` (#277). The serde shapes match the Swift `Codable`
//! output as the session files write it (`JSONEncoder.sessionFiles`, ISO 8601 dates), and the
//! agent view's text is the Swift one, character for character (13 §2).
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
    ActionOutcome, AlertAction, AppState, DeviceAlert, DeviceButton, DeviceFrame, DriverLauncher,
    ElementAction, ElementQuery, ElementTarget, Interruption, LaunchedDriver, Method, UIDriver,
    UIDriverHealth,
};
pub use lifecycle::{
    Appearance, BatteryState, CrashReport, DeviceId, DeviceInfo, DeviceLifecycle, DeviceLocale,
    DeviceRecording, DeviceSettings, DeviceSpec, DeviceState, LogLevel, LogLine, OsVersion,
    StatusBar,
};
pub use screen_frames::{Frames, ScreenFrames};
pub use session::{
    ActionReport, AlertCheck, Committed, DeviceSession, ElementCheck, ScrollDirection,
    SessionTiming, Settling, SnapshotCheck, WaitReport,
};
pub use trace::InteractionTrace;

/// Re-exported for implementors of the ports.
pub use async_trait::async_trait;
