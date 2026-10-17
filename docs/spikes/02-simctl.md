# Spike S2 — simctl lifecycle

> **Archive.** M0 spike findings, kept for history and not maintained. What was decided is in the ADRs and
> [11-decisions](../11-decisions.md); for how the code works today read the current docs.

Date: 2026-10-03 · Xcode 27.0 · iPhone 17 simulator, iOS 27.0 · fixture app.
Reproduce with `CRAMPET_E2E=1 swift test --filter DeviceIOSE2ETests` (`simctlCollectsEvidence`): it prepares the
device, sets a permission, records video while the fixture's `bug-crash-settings` variant crashes in Settings › About,
then reads the app's logs and the crash report.

## What was built
`DeviceLifecycle` (Device context) gained `prepare(_:settings:)`, `setPermission(_:_:appID:on:)`,
`startVideo(on:to:) -> Recording`, `appLogs(appID:on:since:)` and `crashReports(appID:on:since:)`, with the
platform-neutral types `DeviceSettings` (appearance, `DeviceSettings.StatusBar`), `Permission`/`Permission.State`, `DeviceRecording`,
`LogLine` and `CrashReport` (in `Sources/Device/Lifecycle/`). `SimctlLifecycle` implements them in extension files by
area; unit tests in `SimctlEvidenceTests` replay simctl output and real-shaped `.ips` reports.

## Results

| Capability | Mechanism | Measured |
|---|---|---|
| Appearance, status bar | `simctl ui … appearance`, `simctl status_bar … override` | read back through `status_bar list` / `ui appearance` ✅ |
| Permissions | `simctl privacy … grant/revoke/reset` | ✅, except camera and notifications (no simctl service) |
| Video | `simctl io … recordVideo --codec=h264`, SIGINT to stop | ready in 0.16–0.5 s; stop ~0.02 s; ~3 MB for a ~10 s crash |
| App logs | `simctl spawn … log show --style ndjson --info --start @<epoch>` | 1,200 lines (5 from the app) in 1.6 s |
| Crash reports | host `~/Library/Logs/DiagnosticReports/*.ips` | report 4–6 s after the crash; exception, termination, symbolised frames |

## Findings
1. **No notifications or camera in `simctl privacy`.** The fixture's own permission prompt (notifications) can't be
   pre-granted; `setPermission` throws `UNSUPPORTED` with a hint, and flows handle the system prompt (`alert`).
   - Update 2026-10-05: on the iOS 27 simulator the notifications request never shows a prompt (it stays pending,
     after a reinstall and after erasing the simulator), so it can't test SpringBoard alerts. The fixture now also
     asks for location (Settings → "Use my location"), which prompts reliably; `UIDriverE2ETests.springBoardAlert`
     reads it as a system surface and dismisses it with "Don't Allow".
2. **Simulator crash reports don't carry Swift's `fatalError` message**: only `EXC_BREAKPOINT (SIGTRAP)` and
   "Trace/BPT trap: 5". The message (`AboutUIKitView.swift:27: Fatal error: bug-crash-settings`) is in the app's
   unified log, with an empty subsystem. Triage needs both: the report for the stack, the log for the reason.
   `CrashReport.reason` still reads the report's `asi` messages where a platform puts them there.
3. **The report arrives a few seconds late** (4–6 s here), so whoever sees the app die polls `crashReports` for a
   while (the E2E test waits up to 60 s).
4. **Simulator reports name their device** in `coalitionName` (`com.apple.CoreSimulator.SimDevice.<udid>`), so
   reports from other simulators or the Mac are filtered out reliably.
5. **`log show` rejects ISO 8601 dates** but accepts `@<epoch seconds>`, which also avoids time-zone mistakes.
6. **Almost all log lines are the system's**: UIKit, FrontBoard and other `com.apple.*` subsystems inside the app's
   process (1,195 of 1,200). `LogLine.isSystem` lets triage keep the app's own lines.
7. **`recordVideo` must always be stopped.** A failed test once left one recording; the E2E test now stops it on every
   path, and `DeviceSession` (M1) must do the same.
8. **One simulator runs one XCUITest session at a time**: two E2E tests starting drivers in parallel interrupted each
   other's `xcodebuild`, so the suite is `.serialized` (and the engine must never start two drivers on one device).

## Not done
- Live log streaming (`log stream`): reading after the fact covers run evidence; streaming waits for a UI need.
- Locale (needs a reboot or `defaults write` before boot; belongs to the device spec), push, location, `capabilities`.
