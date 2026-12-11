# 05 — Device layer

The **`device` context** holds the platform-neutral element model, the ports a platform implements (the device's
lifecycle, the UI driver and how that driver is built and started) and `DeviceSession`, which the rest of Crampet acts
through. The **`device-ios` adapter**, with `driver-client` (the `/v1` client every platform shares), is the only code
that knows how iOS simulators are controlled: simctl, CrampetDriver's build, launch and HTTP API, snapshot
normalisation and the Xcode tools. `ElementSelector`s are a `flows` concept, so `device` doesn't know them: selector
matching lives in `execution` (`SelectorMatcher`).
Decisions: [ADR-0002](adr/0002-own-xcuitest-driver.md) (own XCUITest driver),
[ADR-0008](adr/0008-platform-neutral-device-layer.md) (platform-neutral seams) and
[ADR-0010](adr/0010-ddd-bounded-contexts.md) (bounded contexts).

## Parts

Read the part you need, not all of them.

- [Interfaces](device-layer/interfaces.md): the ports and their rules, how an action reaches an element, element
  fingerprints, screen frames
- [iOS: simctl and CrampetDriver](device-layer/ios.md): simulator lifecycle, the driver's build and launch, the app under test, API, snapshot, input, hard problems
- [Snapshot normalisation](device-layer/snapshot-normalisation.md): raw snapshot to `ElementNode`, the call chain to the agent view, where each type is built
- [Android plan](device-layer/android.md): planned (M10); the seams that exist now and how a raw snapshot would map
