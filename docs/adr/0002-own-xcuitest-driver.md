# 0002 — Own XCUITest driver (CrampetDriver) + simctl behind `DevicePort`
Status: Accepted · Date: 2026-09-26

## Context
With an all-Swift codebase (ADR-0001), agent-device (Node) isn't an option as a library. We need snapshots with
accessibility identifiers, reliable input, system alerts, and a path to real devices and Android.

## Decision
- Lifecycle (boot, install, launch, permissions, screenshots, video, logs) uses `xcrun simctl`.
- UI snapshots and input use **CrampetDriver**, our own XCUITest UI-test bundle serving a small, versioned,
  platform-neutral HTTP API (`/v1`) from inside the simulator. Its types (and the server/router) are shared with the host via the `Driver` module (`CrampetDriver`).
- The driver stays dumb (snapshot + coordinate input). Matching, waits and scrolling logic live on the host (ADR-0004).
- Everything is behind `DevicePort` in `CrampetDevice`.

## Alternatives considered
- **AXe / idb frameworks** (Swift/ObjC, MIT): fastest start and no XCTest boot, but simulator-only and built on private
  CoreSimulator frameworks that can break with Xcode releases.
- **Fork agent-device's Swift runner** (MIT): the hard edge cases are solved, but it's an internal, unversioned protocol
  and a large fork to maintain. We use it as a **reference** instead.
- **WebDriverAgent**: mature but ObjC, heavy, and a WebDriver protocol we don't need.
- **agent-device via CLI**: reintroduces Node.
- **FlyingFox** for the driver's HTTP server: considered and dropped for now (2026-09-30). The hand-rolled server is
  ~150 lines, unit-tested through `DriverRouter`, and adds no dependency.

## Consequences
+ Public Apple APIs only; physical devices possible later; the richest element data; full control of performance and protocol.
+ The same HTTP API can be implemented by a Kotlin Android driver.
− Significant edge-case work: text-entry readiness, system modals, keyboard, idle waits, XCTest exceptions (see
  05-device-layer §3). Budgeted in M0/M1.
− Driver cold start (XCTest boot) per device session; mitigated by keeping it alive across flows.

## Validation
S1 targets: snapshot < 300 ms, tap < 150 ms, cold start < 20 s, identifiers visible for SwiftUI controls, alerts
reachable via SpringBoard, and secure-field typing works.

**Result: go** (2026-10-05, owner decision). All S1 targets were met except the tap, accepted in D4:
- [S1](../spikes/01-driver.md): cold start 12.2 s, snapshot median 52 ms, identifiers visible, SpringBoard alerts and
  secure-field typing work. A tap takes ~450–600 ms with animations off, because XCTest waits for the app to go idle;
  D4 accepts that floor rather than use private API. Zero wrong-target taps under an overlay and a layout shift;
  coordinate fallback rate 0%.
- [S5](../spikes/05-agent-loop.md): the Operator's 15/15 runs drove the fixture through the driver with no wrong
  targets and no driver refusals.
