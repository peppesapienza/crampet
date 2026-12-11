# CrampetDriver (iOS)

Crampet's own XCUITest runner. `CrampetDriverHost` is an empty SwiftUI app that UI tests need as a host, and
`CrampetDriverUITests.testServe()` runs a long-lived HTTP server (on SwiftNIO, `127.0.0.1:<port>`)
inside the simulator that the host process drives.

Everything that doesn't need XCTest is the Swift package `CrampetDriverCore/`: the `/v1` types, the router and the
HTTP server. Its tests run on macOS without a simulator, and check the wire format against `contracts/driver/`:
`swift test --package-path drivers/ios/CrampetDriverCore`.

How it will be launched:
1. Build once per Xcode version: `xcodebuild build-for-testing -project drivers/ios/CrampetDriver.xcodeproj -scheme CrampetDriver -destination 'generic/platform=iOS Simulator' -derivedDataPath <cache>`.
2. Per device session: copy the `.xctestrun`, inject `CRAMPET_DRIVER_PORT` into `TestingEnvironmentVariables`, then run `xcodebuild test-without-building -xctestrun <file> -destination 'platform=iOS Simulator,id=<udid>'`.

Details: [docs/device-layer/ios.md §3](../../docs/device-layer/ios.md#3-crampetdriver-ios-our-own-xcuitest-runner).
