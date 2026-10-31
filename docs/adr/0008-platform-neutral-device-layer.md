# 0008 — Platform-neutral device layer for future Android
Status: Accepted · Date: 2026-09-26

## Context
v1 is iOS-only, but Android is a likely next platform, and React Native apps need both. Retrofitting platform
neutrality later would touch the runner, synthesis, healing and the flow format.

## Decision
- `DevicePort` = `DeviceLifecycle` (simctl / adb) + `UIDriver` (driver HTTP API), with `DeviceCapabilities` flags.
  As built, there is no `DevicePort` type: the ports are `DeviceLifecycle`, `UIDriver` and `DriverLauncher`, used
  through `DeviceSession`; capability flags wait for Android (D19).
- One normalised `ElementNode` model (role, identifier, label, text, value, placeholder, frame, traits) with documented
  mappings for iOS and Android.
- The driver HTTP API (`/v1`) is platform-neutral. A future Kotlin instrumentation driver implements it, so the host client is reused.
  Its raw element type (`ElementType`) is an open string set of native names, normalised to `Role` by each platform's
  adapter ([05 §5.1](../device-layer/android.md#51-android-how-the-raw-snapshot-maps)).
- Selector matching, waits and scrolling live on the host, so they're shared across platforms.
- The Flow IR supports per-platform selector overrides and `when: { platform }`. `crampet.yaml` holds per-platform targets.
- `BuildStrategy` is chosen per platform. Non-Apple-specific modules stay Linux-buildable (cheaper Android CI).

## Alternatives considered
- **iOS-specific v1, generalise later**: faster by a little; costly refactor across modules later.
- **Adopt a cross-platform driver (Appium) now**: heavy, and conflicts with ADR-0002.

## Consequences
+ Android is additive (new lifecycle, driver, build strategy), not a rewrite; enables "author once, synthesise per platform".
− Slight abstraction overhead in v1; the Role mapping table must be maintained.

## Validation
M1 code review: no iOS-specific types outside the adapters (`DeviceIOS`, the Xcode build strategy); the neutral modules are checked for Linux with `scripts/check-linux-imports.sh` and `scripts/build-linux-modules.sh` (run locally; a Linux CI job was left out to save runner cost).

Review 2026-10-23: Engine keeps adapters per platform (#166) and element text means the same on every platform
(D64). Two iOS-only seams remain, both M7: `XcodeProjectReader` is a port of Projects, and Engine imports `DeviceIOS`,
so it doesn't build on Linux (#170).
