# 05 — Device layer

The **`Device` context** (module `CrampetDevice`) holds the platform-neutral model (`ElementNode`, `Snapshot`,
`ElementQuery`, `InteractionTrace`…), the ports `DeviceLifecycle` + `UIDriver` (together, `DevicePort`), `DriverLauncher`
(builds the driver and starts it on a device, giving a `UIDriver`) and `DeviceSession`.
The **`DeviceIOS` adapter** (`CrampetDeviceIOS`) is the only module that knows how iOS simulators are controlled:
`SimctlLifecycle`, `DriverClient` and `XCUITestUIDriver` (the `UIDriver` port), snapshot normalisation, driver
build/cache/launch/supervision and the Xcode tool helpers.
`ElementSelector`s are a Flows concept, so `Device` doesn't know them: selector matching lives in `Execution` (`SelectorMatcher`).
Decisions: [ADR-0002](adr/0002-own-xcuitest-driver.md) (own XCUITest driver),
[ADR-0008](adr/0008-platform-neutral-device-layer.md) (platform-neutral seams) and
[ADR-0010](adr/0010-ddd-bounded-contexts.md) (module structure).

## Parts

Read the part you need, not all of them.

- [Interfaces](device-layer/interfaces.md): ports, `DeviceSession`, how an action reaches an element, element fingerprints
- [iOS: simctl and CrampetDriver](device-layer/ios.md): simulator lifecycle, the driver's build and launch, the app under test, API, snapshot, input, hard problems
- [Snapshot normalisation](device-layer/snapshot-normalisation.md): raw snapshot to `ElementNode`, the call chain to the agent view, where each type is built
- [Android plan](device-layer/android.md): not v1; the seams that exist now and how a raw snapshot would map
