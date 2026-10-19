# 05 — Device layer: iOS: simctl and CrampetDriver

Part of [05 — Device layer](../05-device-layer.md); read that first for the context.

## 2. iOS lifecycle via `simctl` (no driver needed)

| Need | Mechanism |
|---|---|
| list/boot/shutdown/erase | `xcrun simctl list -j`, `boot`, `bootstatus -b`, `shutdown`, `erase` |
| install/uninstall | `simctl install`, `simctl uninstall` (clearState = uninstall + install) |
| launch with args/env | `simctl launch --terminate-running-process <udid> <bundleId> args…`, env via `SIMCTL_CHILD_*` |
| deep links | `simctl openurl` |
| permissions | `simctl privacy <udid> grant|revoke|reset <service> <bundleId>`. No camera or notifications service: those prompts are handled in the flow (`UNSUPPORTED` from `setPermission`) |
| appearance / status bar | `simctl ui <udid> appearance`, `simctl status_bar <udid> override …` |
| push | `simctl push` |
| location | `simctl location` |
| screenshot / video | `simctl io <udid> screenshot`, `simctl io <udid> recordVideo --codec=h264` (ready when it prints "Recording started", ~0.2 s; stopped with SIGINT) |
| logs | `simctl spawn <udid> log show --style ndjson --info --start @<epoch> --predicate 'process == "<CFBundleExecutable>"'` (the executable from `simctl appinfo`; `@<epoch>` because `log show` rejects ISO dates). Lines from `com.apple.*` subsystems are marked `isSystem` |
| crashes | `.ips` files in the host's `~/Library/Logs/DiagnosticReports`, written ~4–6 s after the crash: header line with `bundleID`, body with `coalitionName` `com.apple.CoreSimulator.SimDevice.<udid>`, exception, termination and the faulting thread. Swift's `fatalError` message is **not** in a simulator report; it's in the app log |

`SimctlLifecycle` (in `DeviceIOS`) implements `DeviceLifecycle` with these. All shell-outs go through one `ProcessRunner` (shared `Processes` module, ADR-0011)
(async, cancellable, timeout, captured output, structured errors).

## 3. CrampetDriver (iOS, our own XCUITest runner)

### What it is
`drivers/ios/CrampetDriver.xcodeproj` contains:
- `CrampetDriverHost`: an empty iOS app that XCTest UI tests need as a host.
- `CrampetDriverUITests`: one long-running test method, `testServe()`. It starts an HTTP/1.1 server
  (`CrampetHTTP`, SwiftNIO; [ADR-0011](../adr/0011-shared-processes-and-http-modules.md)) on `127.0.0.1:<port>` and serves until told to stop. Only the XCTest-bound
  parts live in the bundle (`Driver`, `SnapshotReader`, `ActionPerformer`, `ElementTypeNames`); the server and
  router come from the `Driver` module's `Server/` folder and are unit-tested on macOS without a simulator. Simulators share the host
  network stack, so the host connects to localhost directly.
- It depends on the `Driver` module (`CrampetDriver`, from the root package) for request/response types and the server. This is the one
  benefit of all-Swift that removes a whole class of contract bugs: host and driver share `Codable` types.

### Build & launch
Implemented in `DeviceIOS/XCUITest` (`DriverBuild`, `DriverProcess`) and verified end to end by
`DeviceIOSE2ETests` (`CRAMPET_E2E=1`).
1. `DriverBuild` runs `xcodebuild build-for-testing -project drivers/ios/CrampetDriver.xcodeproj -scheme CrampetDriver
   -destination 'generic/platform=iOS Simulator'` into a cache under `~/Library/Application Support/Crampet/drivers/ios/`.
   - Cache key: `<Xcode build version>-<hash>`, where the hash is SHA-256 over `drivers/ios`, `Sources/Driver` and
     `Package.swift` (ignoring `xcuserdata` and Markdown). A new Xcode or any driver change means one rebuild;
     everything else is a cache hit (~0.1 s).
   - Only `Build/Products` is kept (an `.xctestrun` references its products relative to itself, ~8 MB), moved into
     place atomically. Package clones are shared across keys in `SourcePackages/`.
   - Cold build: 18–23 s measured (2026-09-30, Xcode 27.0). The first build also clones the root package's
     dependencies (~550 MB, all of them, though the driver only needs `Driver`). Sources ship inside the app
     bundle / CLI install; prebuilt products are a later optimisation. Until O1 (#14) decides how an installed
     CLI finds them, `DriverBuild.defaultSourceRoot()` is the Crampet checkout the module was compiled in (`swift run
     crampet`), and the one place that changes. `crampet doctor` builds the driver this way.
2. Per device session, `DriverProcess` picks a free loopback port and a random token and runs
   `xcodebuild test-without-building -xctestrun <file> -destination id=<udid>
   -only-testing:CrampetDriverUITests/CrampetDriverUITests/testServe` as a supervised child, with
   `TEST_RUNNER_CRAMPET_DRIVER_PORT` / `TEST_RUNNER_CRAMPET_DRIVER_TOKEN` in its environment. xcodebuild strips the
   `TEST_RUNNER_` prefix and passes the rest to the test runner, so the `.xctestrun` is used as built (no copying or
   editing `TestingEnvironmentVariables`). Its output goes to a log file.
3. Poll `GET /v1/health` (every 250 ms, 2 s per request) until it answers with this host's `protocolVersion`.
   Cold start is 5–12 s (S1 and the E2E test); the default budget is 60 s. An early exit or a timeout fails with
   `DRIVER_START_FAILED` and the log tail.
4. Keep the driver alive across flows in a run. `DriverProcess` watches the child and reports `.exited(code)` if it
   dies; `stop()` sends `/v1/shutdown`, then escalates SIGINT → SIGTERM → SIGKILL. Restart on crash or health failure
   (`restart()`), with the restart recorded as an `environment` event (Engine, later).

### The app under test
`XcodeBuildStrategy` (`DeviceIOS/Build`, the `BuildStrategy` port of Projects) builds the project's iOS target. Unlike
the driver, it keeps no cache of its own: Xcode's incremental build decides what changed (D47).
- `xcodebuild build -quiet -project|-workspace <root>/… -scheme S -configuration C
  -destination 'generic/platform=iOS Simulator' -derivedDataPath <dd> -skipMacroValidation
  -skipPackagePluginValidation ARCHS=<this Mac's arch> CODE_SIGNING_ALLOWED=NO
  CONFIGURATION_BUILD_DIR=<dd>/Build/Products/<C>-iphonesimulator`.
  - One architecture: a generic destination builds both otherwise, at nearly twice the time. It is the Mac's
    hardware, read at runtime (`hw.optional.arm64`), so an x86_64 Crampet under Rosetta still builds `arm64` for the
    simulator.
  - No signing, which the simulator doesn't need and CI can't provide.
  - No prompt to trust a package's macros and plugins: a CLI build can't answer one.
  - The products folder is passed, so a project that sets its own `CONFIGURATION_BUILD_DIR` or `SYMROOT` still builds
    where Crampet looks for the app. It is the folder Xcode uses by default, so a default project is unaffected.
- `<dd>` is `~/Library/Application Support/Crampet/builds/<projectId>/<checkout>/`. `<checkout>` is a hash of the
  project root's path (resolved, no trailing slash, so every spelling of a folder is one checkout), so two worktrees
  never share Xcode's build database. A `flock` on `<checkout>.lock` serialises builds of one checkout across
  processes (the app and the CLI). `<checkout>.root` holds the root's path and is rewritten by every build, so its time
  is when the checkout was last built.
- **Pruning.** Every build prunes the project's other checkouts, while Xcode builds, whether or not the build
  succeeds. A checkout is removed (DerivedData, copies of the app, any `.discarded-*` beside it, `.lock`, `.root`,
  `.failed.log`) when its recorded root no longer exists (a removed worktree), or when it wasn't built for 30 days
  (`pruneAfter`), by `.root`'s time, or `.lock`'s for a folder that has a lock but no `.root`. A folder with neither
  has never been built and goes at once: the lock that pruning itself takes to remove it is never read as a build.
  - Never pruned: the checkout just built; one whose lock is held (`withExclusiveLockIfFree`, which holds it while
    removing, and `withExclusiveLock` re-takes a lock whose file was removed under it); files that aren't a checkout's
    (a name of 16 hex digits).
  - The deleting runs on `BlockingWork`. It is best effort: a failure leaves the folder for the next build, and a root
    on an unmounted volume counts as gone (the cost of a wrong call is one clean build).
- Measured on the fixture (2026-10-15, Xcode 27.0): about 10 s for a clean build, about 1.2 s for an up-to-date one.
- `force` builds from clean. It moves `<dd>` aside to `<checkout>.discarded-<uuid>`, which is instant, and deletes it
  while Xcode builds. A real DerivedData can take seconds to delete. The next build also deletes any a crash left
  behind.
- Deleting a DerivedData, copying the app and hashing it run on dispatch queues (`BlockingWork`), not on Swift's
  cooperative pool. That pool has one thread per core, so blocking work there would stall the app's other tasks.
  Hashing, which the caller waits for, runs at user-initiated priority; deleting runs at utility priority.
- **The artifact is a copy** (D48). The `.app` is the one in the products folder with the target's bundle id (if none
  matches, `BUILD_FAILED` naming the apps it did build). Inside the lock, the build clones it (`clonefile`: copy on
  write on APFS, so nearly free; a plain copy elsewhere) into `<checkout>.apps/<uuid>/<App>.app` and returns that as
  `Build.artifact`. The lock is released when `build` returns, and the next build of the checkout, above all a `force`
  one, rewrites or deletes the DerivedData, so a caller installing from it could lose the files; the copy is the
  caller's. Copies are swept when they're a day old (`appsKeptFor`), by the next build of the checkout, or with the
  checkout when it's pruned. A caller that keeps one longer copies it.
- A failed build writes its output to `<checkout>.failed.log` and throws `BUILD_FAILED` with that path, like
  `DriverBuild`. No usable Xcode is `TOOLCHAIN_MISSING`. Errors from the file system (the lock's folder, the copy,
  reading the app to hash it) are `CrampetError`s too, not Foundation's.
- `Build.fingerprint` is SHA-256 over every file in the copy (16 hex digits), taken after the lock is released, so it
  doesn't hold up other builds. A run records it, so two runs show whether the app under test changed. It covers the
  whole bundle because a Debug build's code is in `<App>.debug.dylib`, not the executable. Every build hashes the
  whole app, a few hundred ms for a large one. That isn't worth a manifest of file sizes and times to skip: it would
  be the cache state D47 rejected, and could go stale.

### DeviceIOS layout
One module, colocated by concern:
```
Sources/DeviceIOS/
  Toolchain/      Xcode (dev dir, version, device viewer), `.xcrun` commands, the one `xcodebuild` entry point;
                  ProcessRunner itself lives in `Processes`
  Files/          file helpers the builds share: content hashes, an exclusive `flock`, `BlockingWork`
  Simulator/      SimctlLifecycle (DeviceLifecycle on `xcrun simctl`; later methods go here, split by area)
  XCUITest/       DriverClient (typed HTTP client), DriverBuild, DriverProcess
                  XCUITestUIDriver (the UIDriver port, since S5)
                  XCUITestDriverLauncher (the DriverLauncher port: DriverBuild, then DriverProcess; #13)
  Normalization/  RawSnapshot → Snapshot as internal conversion initializers (`Snapshot(_:generation:appID:takenAt:)`,
                  `Role(_ elementType:)`); public entry `DriverClient.snapshot(of:generation:)` (S3, 2026-10-02)
  Build/          XcodeBuildStrategy (Projects.BuildStrategy): builds the app under test (above); Checkout
                  (one checkout's files) and their pruning; Architecture (this Mac's)
```

### API
The platform-neutral HTTP API is specified in [08-interfaces](../08-interfaces.md#1-driver-http-api-v1). Every
command carries a `commandId`, so a retried request whose first attempt is still executing attaches to that attempt
instead of running twice (idempotency).

### Snapshot
- `XCUIApplication(bundleIdentifier:).snapshot()` returns an `XCUIElementSnapshot` tree, flattened to
  `RawSnapshot.Node { elementType, identifier, label, title, value, placeholderValue, frame, isEnabled, isSelected, hasFocus, children }`.
- One call per snapshot. Never query elements one by one, which is slow.
- Options: `maxDepth`, `interactiveOnly` (applied host-side for the agent view; the raw tree is kept for evidence).
- System surfaces (alerts, permission prompts, keyboard) come from `XCUIApplication(bundleIdentifier: "com.apple.springboard")`
  and are merged into the snapshot with a `surface: .system` flag. An app's own alerts (SwiftUI `.alert`) are not
  system surfaces: they're in the app's tree as an `alert` node, which hides the screen underneath, and each button is
  nested in a button with the same label and identifier (iOS 27; [S1](../spikes/01-driver.md#in-app-alerts-2026-10-05)).
  The snapshot keeps both, because the driver's XCTest queries see both: the host's identity query for the outer one
  carries `index: 0`. The agent view hoists the inner twin (one line, the outer ref), and `SelectorMatcher` must count
  a node nested in a twin (same role, identifier and label) as the same element, so `{ id: "suc.deleteCancel" }`
  matches once (D21). Likewise a static text that only repeats its parent's name (a `NavigationLink` row's title, inside
  its button): the agent view drops it, and `SelectorMatcher` counts it as the parent when a selector matches both
  (`ElementNode.repeatsName(of:)`, shared by the two).

### Input
- Element actions are `POST /v1/act`: resolve the `ElementQuery` via `XCUIElementQuery`, then call the XCUIElement API
  on the result, with the fallback ladder from §1.1. Identifier queries use `matching(identifier:)`, which is the fast
  path; other attributes use an `NSPredicate` on `elementType`/`label`/`title`.
- Text: the driver taps the field (`element.tap()`, the usual XCTest way) until the field itself has keyboard focus
  (`hasKeyboardFocus`, on it or a descendant), tapping again each second, then types into it with `element.typeText()`,
  which XCTest refuses unless that element has focus. It never waits for "a keyboard": the previous field's may still
  be up, and a minimized one never shows (#88). `replace: true` clears first (⌘A + delete, then per-character
  deletes, verifying the field is empty); see [08-interfaces](../08-interfaces.md) for the error codes.
- XCUITest types like a hardware keyboard, so iOS may minimize the software keyboard after typing: it parks below the
  screen and its accessory bar drops to the bottom, then it comes back (within 0.5 s, measured). `hideKeyboard` waits
  for it, and fails with `KEYBOARD_NOT_READY` if it stays minimized (D53).
- Before an element action, a target whose centre is under a navigation bar, tab bar or toolbar at the screen's edge
  (one under a third of the screen high: SwiftUI also hosts toolbars in full-screen elements), or off screen, is dragged
  clear in its scroll view (D56). The occlusion check takes a target's content from the tree, not its frame, and counts
  those bars as covering their whole frame: on a tall iPhone a list row scrolled under the floating tab bar got the
  "Pay" tab's tap (#126).
- `XCUICoordinate` is used only for explicit `point` targets, raw `swipe` gestures, the resolved-frame fallback and the
  drag that scrolls a target clear.
- Alerts are handled through SpringBoard buttons, matched by label (host-side policy picks accept/dismiss). With an
  `appId`, the `alert` command also handles the app's own alerts and sheets; it counts only the outermost buttons, so
  a nested SwiftUI button is one button.
- Animations: validated in S1. The app under test opts in with a launch argument (`-crampetDisableAnimations` in the
  fixture) that calls `UIView.setAnimationsEnabled(false)`; that cuts a tap from ~750 ms to ~410 ms. No private XCTest
  API (D4).

### Known hard problems (budget for them; agent-device's runner is proof they exist)
agent-device's MIT runner (`apple/runner` in their repo, about 120 Swift/ObjC files) is a useful **reference**
for how these were solved. Read it; don't vendor it wholesale.
- Text-entry readiness and focus (keyboard not yet up, secure fields, autocorrect, hardware-keyboard setting).
- System modals appearing asynchronously over the app (permissions, "Save password?", tracking prompt).
- Elements that `snapshot()` misses or reports with odd frames (SwiftUI containers, web views, custom controls).
- Partially obscured elements: scroll-into-view, choosing a hit point inside the visible part, and detecting overlays
  (the resolved-frame fallback must not tap through a sheet).
- The XCUIElement API's wait-for-idle can stall on animated apps. Bound it with timeouts, and fall back (§1.1).
- XCTest waiting for app idle, and main-thread-busy apps that make every command slow.
- XCTest failures, which XCTest records as issues on the running test rather than throwing. The driver must turn
  them into error responses instead of failing its one long-running test or passing silently.
- Orientation, safe areas, and Dynamic Type affecting frames.

### Performance targets (measured in S1, [spike doc](../spikes/01-driver.md))
- Snapshot of a typical screen under 300 ms: ✅ median 52 ms.
- `act(.tap)` round-trip under 250 ms: ❌ ~450–600 ms with animations off. About 330 ms is XCTest's fixed idle wait on
  the public API; accepted (D4).
- Driver cold start under 20 s: ✅ 4.5–12 s.
- Fallback rate on the fixture app under 5%: ✅ 0 of 100 actions.
- Wrong-target taps under an overlay or a layout shift: ✅ 0 (target: zero).
