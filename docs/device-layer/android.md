# 05 — Device layer: Android plan

Part of [05 — Device layer](../05-device-layer.md); read that first for the context.

## 5. Android plan

Planned (M10, was M7; #67), built in Rust after the migration ([13-rust-rebuild](../13-rust-rebuild.md), D73), so
the Swift names below become crates (`DeviceAndroid` → `crampet-device-android`). Nothing below is built except the seams it names: the `Device` ports, the per-platform adapters in
`Engine`, and the reserved flow keys.

- **Adapter:** a `DeviceAndroid` module next to `DeviceIOS`, implementing the same `Device` ports.
- **Lifecycle:** `AdbLifecycle` + `EmulatorManager` (`adb`, `emulator -avd`, `avdmanager`). Uses `pm clear` for clearState
  (the `clearStateInPlace` capability), `pm grant`/`revoke`, `am start` with extras, `screencap`, `screenrecord`, and `logcat`.
- **UI driver, preferred:** `drivers/android/`, a Kotlin instrumentation APK (UiAutomator) implementing the **same
  `/v1` HTTP API**, reached through `adb forward`. The host driver client (today `DriverClient` in `DeviceIOS`) is reused as-is, extracted into a shared adapter (#169).
- **UI driver, interim option:** Appium's UiAutomator2 server APK (Apache-2.0) behind an adapter implementing `UIDriver`.
- **Spike option:** `uiautomator dump` + `input` over adb. Slow, and it can't type non-ASCII. Only for experiments.
- **Build:** `GradleStrategy` (`./gradlew :app:assembleDebug`, artifact from the build outputs).
- **Differences to model as capabilities:** hardware back, in-place clear state, and permission dialogs owned by
  `com.android.permissioncontroller` (not SpringBoard). The biometrics and push mechanisms also differ.
- **Phase 2 suggestions:** `Modifier.testTag` + `testTagsAsResourceId`, or `android:id`, instead of `accessibilityIdentifier`.

### 5.1 Android: how the raw snapshot maps

`RawSnapshot.Node.elementType` is an `ElementType`, an open string set, and it never leaves the device layer. Each adapter's
normaliser maps it to `Role` (the iOS one in `DeviceIOS`, the Android one in `DeviceAndroid`). Flows, selectors and
agents only ever see `Role`, which keeps flows portable across platforms.

| `RawSnapshot.Node` field | iOS (XCUIElementSnapshot) | Android (UiAutomator) |
|---|---|---|
| `elementType` | `XCUIElement.ElementType` case name (`button`) | `className` (`android.widget.Button`) |
| `identifier` | `accessibilityIdentifier` | `resource-id`, or Compose `testTag` with `testTagsAsResourceId` |
| `label` | `label` | `contentDescription` |
| `title` | `title` | `text` |
| `value` | `value` | `checked` state for toggles, progress for sliders |
| `placeholder` | `placeholderValue` | `hint` |
| `frame`, `isEnabled`, `isSelected`, `hasFocus` | same | `bounds` in dp, `enabled`, `selected`, `focused` |

The driver reports what the platform says; the Android normaliser then applies D64, so `ElementNode`'s text fields
mean the same as on iOS: `label` is `contentDescription`, else the `text` of a node that isn't editable; `text` is a
static text's `text`; an editable field's `text` is its `value`. Without that, `tapOn: { label: "Sign in" }` written
on iOS would miss an Android `Button` whose only name is its `text`
([§4](snapshot-normalisation.md#4-snapshot-normalisation--elementnode)).

- **Identity round trip is unchanged.** The host echoes `elementType` from the snapshot in `ElementQuery`; the Kotlin
  driver re-resolves by `className` + `resourceId` (UiAutomator `By.clazz()` / `By.res()`), matches a query's `label`
  and `text` by D64's rules, as the host built them, and refuses otherwise (§1.1).
- **Units.** `ElementNode` frames, `ElementTarget.point` and swipes are in points; on Android the driver converts
  `bounds` from px to dp with the display's density, both ways, so the host's tolerances (24 pt drift, 32 pt scroll
  bars) mean the same. Screenshots and frames stay in pixels.
- **Device ids.** A shut-down emulator is known by its AVD name, a booted one by its adb serial (`emulator-5554`),
  which changes between boots. `DeviceID` is the AVD name, stable across `list` and `boot` as `DeviceSpec.select`
  needs; the lifecycle maps it to the serial while the emulator runs.
- **Creating devices.** `boot` creates the model when none matches (D66): on Android, `avdmanager create
  avd` with the newest installed system image that fits, named as on iOS (`Crampet <model> (Android <version>)`), so
  `deleteCreated` (`avdmanager delete avd`) removes only those.
- **Timings.** `DeviceSession`'s swipe duration (500 ms) and the 24 pt drift were measured with XCTest; they become
  per-platform settings with the shared driver client (#169).
- **Snapshot additions** (additive, optional `RawSnapshot.Node` fields, so still v1): `isClickable`, `isCheckable` /
  `isChecked`, `isScrollable`, `isPassword` (a password `EditText` normalises to role `secureTextField`).
- **Compose caveat.** Compose nodes often report `className` `android.view.View`; the real type is the semantics
  `Role`. Open decision: encode it in `elementType` (e.g. `compose.Button`) or add a `semanticRole` field.
- **Shared host client (#169):** move the platform-neutral host HTTP client and the generic half of snapshot
  normalisation out of `DeviceIOS`, shared by `DeviceIOS` and `DeviceAndroid`, with language-neutral JSON fixtures of
  the `/v1` wire format that the Swift and Kotlin drivers' tests both read. Boundary #2 would then read "only device
  adapters know the driver's HTTP API".
- **Engine and projects (#170):** `Engine.Adapters` already keeps adapters per platform (#166). Still iOS-only:
  inspecting a project (`XcodeProjectReader`, a port of Projects) and building Engine at all, which imports `DeviceIOS`
  and so only builds on macOS. Android CI on Linux needs both.
- **Flow format (#71, #171):** per-platform selector overrides, `platforms`, `when: { platform }` and the `back`
  step are reserved keys today (D13).
