// iOS device adapter (module CrampetDeviceIOS): implements the Device context's ports for iOS simulators.
// The only module that shells out to simctl/xcodebuild or talks to the driver over HTTP.
// - Toolchain/: `Xcode` (developer dir, version, device viewer), `.xcrun` commands and
//   `XcodebuildProjectReader` (the Projects context's `XcodeProjectReader` port: schemes and the apps
//   they build); subprocesses run through `ProcessRunner` from CrampetProcesses.
// - Simulator/: `SimctlLifecycle`, the `DeviceLifecycle` port on `xcrun simctl`.
// - XCUITest/: `DriverClient` (typed HTTP client), `DriverBuild` (cached build-for-testing) and
//   `DriverProcess` (launch + supervision of CrampetDriver), and `XCUITestUIDriver`, the `UIDriver`
//   port on the driver.
// - Normalization/: the driver's raw snapshot → the Device context's `Snapshot`.
// Later: `Build/XcodeBuildStrategy`.
// Depends on CrampetPrimitives, CrampetProcesses, CrampetProjects, CrampetDevice and CrampetDriver. See docs/05-device-layer.md.
