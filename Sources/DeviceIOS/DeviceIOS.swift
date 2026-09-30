// iOS device adapter (module CrampetDeviceIOS): implements the Device context's ports for iOS simulators.
// The only module that shells out to simctl/xcodebuild or talks to the driver over HTTP.
// - Toolchain/: `ProcessRunner` (all subprocesses) and `Xcode` (developer dir, version, device viewer).
// - Simulator/: `Simctl` (typed `xcrun simctl`) and `SimctlLifecycle` (the `DeviceLifecycle` port).
// - XCUITest/: `DriverClient` (typed HTTP client), `DriverBuild` (cached build-for-testing) and
//   `DriverProcess` (launch + supervision of CrampetDriver).
// Later: `Normalization/SnapshotNormalizer` and `XCUITestUIDriver` (the `UIDriver` port), and
// `Build/XcodeBuildStrategy`.
// Depends on CrampetPrimitives, CrampetDevice and CrampetDriver. See docs/05-device-layer.md.
