// iOS device adapter (module CrampetDeviceIOS): implements the Device context's ports for iOS
// simulators. The only module that shells out to simctl/xcodebuild or talks to the driver over HTTP.
// - Toolchain/: `Xcode` and `XcodebuildProjectReader`. Simulator/: `SimctlLifecycle`.
// - XCUITest/: the driver's client, build and process supervision, and `XCUITestUIDriver`.
// - Normalization/: the driver's raw snapshot → the Device context's `Snapshot`.
// See docs/05-device-layer.md.
