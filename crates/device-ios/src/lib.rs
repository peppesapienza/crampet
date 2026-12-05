//! The iOS device adapter (`packages/core/Sources/DeviceIOS`, #297): implements the Device
//! context's ports for iOS simulators, and Projects' build ports, on `xcrun simctl` and
//! `xcodebuild` through `crampet-processes`. See docs/05-device-layer.md.
//!
//! - `toolchain`: `Xcode` and `XcodebuildProjectReader`.
//! - `simulator`: `SimctlLifecycle`, with settings, video, app logs and crash reports.
//! - `build`: `XcodeBuildStrategy` and the per-checkout `DerivedData` it keeps.
//! - `driver`: `CrampetDriver`'s build, cache, sources, launch and supervision.
//!
//! - `normalization`: `IosRules`, what iOS's element types mean in a snapshot.
//!
//! The `/v1` client, the `UIDriver` over it and the platform-neutral normalisation are
//! `driver-client`'s (#169). iOS needs a Mac, so the crate is empty on other hosts (D73).
#![cfg(target_os = "macos")]

mod build;
mod driver;
mod files;
mod normalization;
mod simulator;
#[cfg(test)]
mod test_support;
mod toolchain;

pub use build::XcodeBuildStrategy;
pub use driver::{
    BuiltWith, DriverBuild, DriverBuildProduct, DriverProcess, DriverProcessState, DriverProducts,
    DriverSources, SourcesOrigin, XcuiTestDriverLauncher,
};
pub use normalization::IosRules;
pub use simulator::{SimctlLifecycle, VideoRecording, available, available_hint, newest};
pub use toolchain::{Xcode, XcodebuildProjectReader, xcrun};

/// A duration as Swift's `Duration` describes it in a message: `60.0 seconds`, `0.4 seconds`.
pub(crate) fn swift_duration(duration: std::time::Duration) -> String {
    let seconds = duration.as_secs_f64();
    if seconds.fract() == 0.0 {
        format!("{seconds:.1} seconds")
    } else {
        format!("{seconds} seconds")
    }
}
