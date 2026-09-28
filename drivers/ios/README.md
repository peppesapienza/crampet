# CrampetDriver (iOS)

Crampet's own XCUITest runner. `CrampetDriverHost` is an empty SwiftUI app that UI tests need as a host, and
`CrampetDriverUITests.testServe()` will run a long-lived HTTP server (`NWListener` on `127.0.0.1:<port>`) inside the
simulator that the host process drives. The server itself lands in spike S1; today the test is a stub.

How it will be launched:
1. Build once per Xcode version: `xcodebuild build-for-testing -project drivers/ios/CrampetDriver.xcodeproj -scheme CrampetDriver -destination 'generic/platform=iOS Simulator' -derivedDataPath <cache>`.
2. Per device session: copy the `.xctestrun`, inject `CRAMPET_DRIVER_PORT` into `TestingEnvironmentVariables`, then run `xcodebuild test-without-building -xctestrun <file> -destination 'platform=iOS Simulator,id=<udid>'`.

Details: [docs/05-device-layer.md §3](../../docs/05-device-layer.md#3-crampetdriver-ios-our-own-xcuitest-runner).
