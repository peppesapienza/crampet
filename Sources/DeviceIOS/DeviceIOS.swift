// iOS device adapter (module CrampetDeviceIOS): implements the Device context's ports for iOS simulators.
// The only module that shells out to simctl/xcodebuild or talks to the driver over HTTP.
// - Toolchain/: `Xcode` (developer dir, version, device viewer) and `.xcrun` commands; subprocesses
//   run through `ProcessRunner` from CrampetProcesses.
// - Simulator/: `SimctlLifecycle`, the `DeviceLifecycle` port on `xcrun simctl`.
// - XCUITest/: `DriverClient` (typed HTTP client), `DriverBuild` (cached build-for-testing) and
//   `DriverProcess` (launch + supervision of CrampetDriver).
// Later: `Normalization/SnapshotNormalizer` and `XCUITestUIDriver` (the `UIDriver` port), and
// `Build/XcodeBuildStrategy`.
// Depends on CrampetPrimitives, CrampetProcesses, CrampetDevice and CrampetDriver. See docs/05-device-layer.md.
