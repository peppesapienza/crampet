# 05 — Device layer: Android plan

Part of [05 — Device layer](../05-device-layer.md); read that first for the context.

## 5. Android plan (not v1; seams exist now)

- **Adapter:** a future `DeviceAndroid` module next to `DeviceIOS`, implementing the same `Device` ports.
- **Lifecycle:** `AdbLifecycle` + `EmulatorManager` (`adb`, `emulator -avd`, `avdmanager`). Uses `pm clear` for clearState
  (the `clearStateInPlace` capability), `pm grant`/`revoke`, `am start` with extras, `screencap`, `screenrecord`, and `logcat`.
- **UI driver, preferred:** `drivers/android/`, a Kotlin instrumentation APK (UiAutomator) implementing the **same
  `/v1` HTTP API**, reached through `adb forward`. The host driver client (today `DriverClient` in `DeviceIOS`) is reused as-is; extract it into a shared adapter when Android lands.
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
| `value` | `value` | `text` |
| `frame`, `isEnabled`, `isSelected`, `hasFocus` | same | `bounds`, `enabled`, `selected`, `focused` |

- **Identity round trip is unchanged.** The host echoes `elementType` from the snapshot in `ElementQuery`; the Kotlin
  driver re-resolves by `className` + `resourceId` (UiAutomator `By.clazz()` / `By.res()`) and refuses otherwise (§1.1).
- **Expected M7 additions** (additive, optional `RawSnapshot.Node` fields, so still v1): `isClickable`, `isCheckable` /
  `isChecked`, `isScrollable`, `isPassword` (a password `EditText` normalises to role `secureTextField`).
- **Compose caveat.** Compose nodes often report `className` `android.view.View`; the real type is the semantics
  `Role`. Open decision for M7: encode it in `elementType` (e.g. `compose.Button`) or add a `semanticRole` field.
- **Proposal for M7 (not decided):** move the platform-neutral host HTTP client to `Sources/Driver/Client/`, shared by
  `DeviceIOS` and `DeviceAndroid`. Boundary #2 would then read "only device adapters know the driver's HTTP API".
