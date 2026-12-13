//! The iOS device adapter (#297): implements the Device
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
//! The `/v1` client, the `UiDriver` over it and the platform-neutral normalisation are
//! `driver-client`'s (#169). iOS needs a Mac (D73), so on other hosts the crate has only
//! `choosing`, which is about the devices a lifecycle reports and runs nothing.

mod choosing;

#[cfg(target_os = "macos")]
mod build;
#[cfg(target_os = "macos")]
mod driver;
#[cfg(target_os = "macos")]
mod files;
#[cfg(target_os = "macos")]
mod normalization;
#[cfg(target_os = "macos")]
mod simulator;
#[cfg(all(test, target_os = "macos"))]
mod test_support;
#[cfg(target_os = "macos")]
mod toolchain;

pub use choosing::{available, available_hint, newest};

#[cfg(target_os = "macos")]
pub use build::XcodeBuildStrategy;
#[cfg(target_os = "macos")]
pub use driver::{
    BuiltWith, DriverBuild, DriverBuildProduct, DriverProcess, DriverProcessState, DriverProducts,
    DriverSources, SourcesOrigin, XcuiTestDriverLauncher,
};
#[cfg(target_os = "macos")]
pub use normalization::IosRules;
#[cfg(target_os = "macos")]
pub use simulator::{SimctlLifecycle, VideoRecording};
#[cfg(target_os = "macos")]
pub use toolchain::{Xcode, XcodebuildProjectReader, xcrun};

/// Milliseconds since `since`, for a log field.
#[cfg(target_os = "macos")]
pub(crate) fn elapsed_ms(since: std::time::Instant) -> u64 {
    u64::try_from(since.elapsed().as_millis()).unwrap_or(u64::MAX)
}

/// A duration as Swift's `Duration` describes it in a message: `60.0 seconds`, `0.4 seconds`.
#[cfg(target_os = "macos")]
pub(crate) fn swift_duration(duration: std::time::Duration) -> String {
    let seconds = duration.as_secs_f64();
    if seconds.fract() == 0.0 {
        format!("{seconds:.1} seconds")
    } else {
        format!("{seconds} seconds")
    }
}
