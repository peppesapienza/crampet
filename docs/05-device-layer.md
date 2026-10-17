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

## 1. Interfaces

```swift
protocol DeviceLifecycle: Sendable {           // iOS: simctl · Android (future): adb/emulator
  associatedtype Recording: DeviceRecording    // a screen recording in progress: file + stop()
  func list() async throws -> [DeviceInfo]
  func boot(_ spec: DeviceSpec) async throws -> DeviceID   // also pins spec.locale (D29), rebooting when it differs
  func shutdown(_ id: DeviceID) async throws
  func prepare(_ id: DeviceID, settings: DeviceSettings) async throws   // appearance, status bar, system prompts (D28)
  func install(_ artifact: URL, on: DeviceID) async throws
  func uninstall(_ appID: String, on: DeviceID) async throws
  func launch(_ appID: String, on: DeviceID, arguments: [String], environment: [String: String]) async throws
  func terminate(_ appID: String, on: DeviceID) async throws
  func openURL(_ url: URL, on: DeviceID) async throws
  func setPermission(_ p: Permission, _ state: Permission.State, appID: String, on: DeviceID) async throws
  func screenshot(on: DeviceID) async throws -> Data
  func startVideo(on: DeviceID, to: URL) async throws -> Recording
  func appLogs(appID: String, on: DeviceID, since: Date) async throws -> [LogLine]
  func crashReports(appID: String, on: DeviceID, since: Date) async throws -> [CrashReport]
  func crashReport(appID: String, on: DeviceID, since: Date) async throws -> CrashReport?   // waits as long as the platform takes to write one (iOS: 8 s)
  // later: capabilities, push, location
}

protocol UIDriver: Sendable {                  // iOS: XCUITestUIDriver (CrampetDriver over HTTP) · Android (future)
  func health() async throws -> UIDriverHealth             // driverVersion, osVersion, deviceName, uptime
  func appState(of appID: String) async throws -> AppState // notRunning | background | foreground | unknown
  func activate(_ appID: String) async throws -> AppState  // to the foreground (launches it if not running)
  /// The app's screen, normalised by the adapter; refs are only unique within it (DeviceSession renumbers them).
  func snapshot(of appID: String, generation: Int) async throws -> Snapshot
  /// Re-resolves the target by identity *at action time* and acts on the element itself (see §1.1).
  func act(_ action: ElementAction, on target: ElementTarget, in appID: String, timeout: Duration) async throws
    -> ActionOutcome
  func swipe(from start: Point, to end: Point, duration: Duration) async throws   // raw gestures only
  /// Alert-style prompts: system ones (permissions) first, then the app's alerts and sheets.
  func alert(in appID: String, timeout: Duration) async throws -> DeviceAlert?         // nil: none showed in time
  func handleAlert(_ action: DeviceAlert.Action, in appID: String, timeout: Duration) async throws -> DeviceAlert
  func pressButton(_ button: DeviceButton) async throws    // home · back (Android; UNSUPPORTED on iOS)
  func hideKeyboard(in appID: String) async throws
}
// XCUITestUIDriver: every method verified on a simulator by UIDriverE2ETests (CRAMPET_E2E=1), 2026-10-05.
// Not on the port: screenshots (DeviceLifecycle's), and animations: the app under test turns them off with a
// launch argument (`-crampetDisableAnimations`; D4), since XCTest has no public API to do it from outside the app.

struct Alert { let title: String?; let message: String?; let buttons: [String]   // untrusted screen text
  enum Action { case accept, dismiss, tapButton(String) } }  // well-known label (Allow/OK…, Don't Allow/Cancel…),
                                                            // else last/first button; ALERT_NOT_FOUND when none
enum DeviceButton { case home, back }

/// What the rest of Crampet uses: refs, identity queries, actions with an effect check. Built in S5.
actor DeviceSession {                                     // init(appID:driver: some UIDriver, …), stored as any UIDriver
  struct ActionReport { let outcome: ActionOutcome?; let changed: Bool; let snapshot: Snapshot }
  var latest: Snapshot? { get }                            // the screen refs resolve against
  func observe() async throws -> Snapshot                  // new snapshot, session refs; becomes `latest`
  func tap(_ ref: ElementRef) async throws -> ActionReport // ref → node → ElementQuery → driver.act → settle
  func fill(_ ref: ElementRef, with text: String) async throws -> ActionReport   // typeText, replace: true
  func hideKeyboard() async throws -> ActionReport
  func element(_ ref: ElementRef) throws -> ElementNode    // stale ref → INVALID_ARGS; system surface → UNSUPPORTED
  func waitUntil(timeout: Duration, _ condition: (Snapshot) throws -> Bool) async throws -> WaitReport   // held + last screen, which becomes `latest`
  func appState() async throws -> AppState
  func waitUntilForeground(timeout: Duration) async throws  // after a launch; polls as waitUntil does; APP_NOT_RUNNING
  func scroll(_ direction: ScrollDirection, in container: ElementRef? = nil) async throws -> ActionReport  // one swipe, then settle; changed == false: at the end
  func fingerprint(of ref: ElementRef) throws -> ElementFingerprint   // latest screen, system surfaces too (§1.2)
  // later: observe(scope:)
}

/// Execution context (not Device): selectors are a Flows concept.
struct SelectorMatcher {
  func match(_ selector: ElementSelector, in snapshot: Snapshot) throws -> Match   // .one(node) | .none | .ambiguous(nodes)
  func match(_ target: Step.Target, in snapshot: Snapshot) throws -> (match: Match, source: Source)   // selector, then fallbacks
}
// The Runner composes them: waitFor = session.waitUntil { matcher.match(selector, in: $0) is .one };
// scrollUntilVisible = scroll + match, bounded by maxScrolls.

/// Identity of one element: exact-match attributes only. No relational logic; that stays on the host.
/// Needs at least one of identifier/label/text; nativeType and index only narrow (never the whole query).
/// `nativeType` is echoed from `ElementNode.nativeType`, never derived from `Role` (several raw types share a role).
struct ElementQuery { var nativeType: String?; var identifier: String?; var label: String?; var text: String?; var index: Int? }

enum ElementTarget {
  case element(ElementQuery, expectedFrame: Rect?)         // normal case
  case point(Point)                                        // only for explicit `point` selectors (grade F)
}

enum ElementAction { case tap, doubleTap, longPress(Duration), typeText(String, replace: Bool), clear, scrollIntoView }

struct ActionOutcome {
  let method: Method                 // .element (XCUIElement API) | .coordinateAtResolvedFrame (fallback) | .point
  let resolvedFrame: Rect?
  let matches: Int                   // must be 1 (or index given)
}
```

Design rules:
- **The host decides *which* element; the driver re-finds it and acts on it in a single request.**
  - Host: normalisation (`DeviceIOS`), ref allocation and waits (`DeviceSession`), selector matching (ranking,
    relational selectors, fallbacks, ambiguity) and scroll-until-visible (`SelectorMatcher` + `Runner` in `Execution`).
    This logic lives in Swift, is unit-tested with recorded snapshots, and is reused for Android.
  - Driver: snapshots, plus acting on an element identified by an exact-match `ElementQuery` at action time.
- **Flows and actions are identity-based, never coordinate-based.** Coordinates from an earlier snapshot are never sent
  to the driver. The only coordinate inputs are explicit `point` selectors (grade F, flagged) and raw `swipe` gestures.
- Refs (`e12`) belong to the session (`SessionRefs`, D10). An element keeps its ref from one screen to the next while
  it's unmistakably the same: its identity query is unique without an index, and its centre is within 24 pt (the
  driver's `TARGET_MOVED` tolerance) of where it was. Anything else gets a new number, and numbers are never reused.
  So agents can batch actions on untouched elements, while a ref whose element changed or left is stale: an error the
  agent recovers from with the screen it was just given, or `observe`.
- Waits poll `snapshot` (250 ms initially, doubling up to 1 s, never past the deadline) until the condition holds or the
  timeout expires. There are no sleeps.
- `scroll` is a raw swipe through the middle of an area, from 70% to 30% of the way across it: a named container, else
  the largest scroll view on screen (one running the way of the scroll first), else the screen. Nothing is aimed at a
  point from the snapshot. The content coasts on after the swipe (~2 s on the fixture's list), and the session settles
  before returning; a scroll that changes nothing means the content is at that end.
- `DeviceSession` runs one call at a time, first come first served: every call waits for
  the previous one to finish, settling and waits included, so concurrent requests (an MCP client running a batch in parallel,
  a UI preview observing during an action) can't interleave snapshots or ref numbering. A queued action resolves its
  ref against the screen at its turn, and a cancelled waiting call leaves the queue without running.

### 1.1 How an action reaches an element

Tapping coordinates taken from a snapshot is unsafe. Between snapshot and tap:
- the layout can shift, or animations and the keyboard can move things;
- the element can become covered by a toast or sheet;
- the element can be off-screen.

Any of these can make a tap "succeed" on the **wrong element**, the worst possible failure for a self-healing tool.
So every element action goes through these steps:

1. **Build the identity query (host).** From the chosen `ElementNode`:
   - use `identifier` when present (with the label if the identifier alone is shared);
   - otherwise use the native type + label, or the native type + text;
   - add `index` only when the snapshot has several identical matches (`Snapshot.query(for:)` counts them as the
     driver will);
   - a query needs at least one identity key (identifier, label or text): role and index only narrow, and the driver
     answers `INVALID_ARGS` to a query without one;
   - attach the expected frame.
2. **Resolve at action time (driver).** The driver runs an `XCUIElementQuery` for that identity and requires exactly one
   match (or the given index). Then:
   - scroll into view if needed;
   - check it is hittable;
   - act on the element itself: `element.tap()`, `element.typeText()` (which also handles focus), and so on.
3. **Fallback, still identity-based.** If the XCUIElement API can't act, the driver taps the centre of the frame it
   **just resolved** in step 2 and reports `method: coordinateAtResolvedFrame`. Two cases trigger this:
   - XCTest's wait-for-idle stalls (apps with constant animation);
   - `isHittable` misreports (a known SwiftUI quirk).

   The fallback rate is tracked per project; a high rate is a diagnostic signal.
4. **Refuse rather than guess.** No match, several matches, or a resolved frame far from `expectedFrame` returns
   `TARGET_NOT_FOUND` / `TARGET_AMBIGUOUS` / `TARGET_MOVED`. Then:
   - the runner re-snapshots and retries within the step's timeout;
   - the agent gets a tool error and calls `observe` again.
5. **Verify the effect (host).** After an action, `DeviceSession` polls until the screen differs from the one before
   and two snapshots in a row agree (or ~3 s pass), and reports `changed` with the settled screen. The agent's tools
   return that screen (D9). For flows (M1): if nothing changed, record a `noEffect` warning, visible in results and an
   input to triage.

Android uses the same pattern: UiAutomator `By.res()` / `By.desc()` / `By.text()` → `UiObject2.click()`.

### 1.2 Element fingerprints

An `ElementFingerprint` records what an element is and where it sits, in selector vocabulary. `InteractionTrace` (M2)
keeps one for the target of every tool call, and synthesis picks selectors from it ([06 §1](06-agents.md#1-roles)).
`Snapshot.fingerprint(of: ref)` builds one (`nil` for a ref that isn't in the snapshot). `DeviceSession.fingerprint(of:)`
does the same against the latest screen, with `element(_:)`'s stale-ref errors; it also accepts system surfaces,
because describing an element isn't acting on it.

```swift
struct ElementFingerprint: Codable, Hashable {
  let role: Role
  let identifier: String?; let label: String?; let text: String?; let value: String?
  let frame: Rect                    // points, exactly as captured
  let isSystem: Bool                 // on an alert, prompt or keyboard drawn by the system
  let ancestry: [Ancestor]           // nearest first, below the application (or up to a system surface's root)
  struct Ancestor { let role: Role; let identifier: String?; let label: String?; let text: String? }
}
```

What's in it and why (D33):
- **The same element on an unchanged screen gives an equal fingerprint.** It holds only what describes the element on
  screen: no ref, generation or time. It also leaves out what changes between two snapshots of one screen (traits:
  focus, selection) and what a selector can't name (`nativeType`, `placeholder`).
- **Look-alikes differ.** Ancestry tells apart the "Edit" button of each card, and the frame tells apart two rows with
  the same text in one list. Every ancestor is kept, unnamed containers too, so nothing is lost before synthesis
  chooses an anchor. An element nested in its twin (D21) is that twin: both refs give the outer one's fingerprint, as
  `SelectorMatcher` counts it.
- **Equality is exact.** The frame isn't bucketed, so a scroll or the keyboard makes a new fingerprint. A grid would
  flip elements that sit on a bucket edge and would lose the position a `point` selector needs. Whether an element
  that moved is still "the same" is up to the consumer, as `SessionRefs` decides with its 24 pt drift.
- **No hash.** Swift's `Hasher` is seeded per process and CryptoKit isn't on Linux (the same reasons as D23). A
  `Codable` value is stored as it is and compared field by field.
- **No ambiguity counts.** Device would count exact matches, but selectors normalise strings (D16) and count a twin
  once (D21). So synthesis checks a candidate selector's uniqueness against the trace's snapshot with selector
  semantics, rather than trusting a count from Device.
- **Stored in the recording, not pointed at.** A trace entry could name its target as `(snapshot, ref)` instead, since
  the snapshot is kept anyway. But a recording should read on its own (an event log, a CI artifact, the review UI)
  without loading a snapshot per action, and a fingerprint costs a few hundred bytes next to tens of KB per snapshot.
- Strings are the snapshot's. Fingerprint a snapshot from `redactingSecrets` when a secret may have been typed
  (boundary 7). The session doesn't know the secrets, so `AgentTools` redacts.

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
  (`CrampetHTTP`, SwiftNIO; [ADR-0011](adr/0011-shared-processes-and-http-modules.md)) on `127.0.0.1:<port>` and serves until told to stop. Only the XCTest-bound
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
The platform-neutral HTTP API is specified in [08-interfaces](08-interfaces.md#1-driver-http-api-v1). Every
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
  nested in a button with the same label and identifier (iOS 27; [S1](spikes/01-driver.md#in-app-alerts-2026-10-05)).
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
- Text: the driver focuses the field with `element.tap()` (the usual XCTest way), waits up to 1 s for the keyboard, then
  types. `replace: true` clears first (⌘A + delete, then per-character deletes, verifying the field is empty); see
  [08-interfaces](08-interfaces.md) for the error codes.
- `XCUICoordinate` is used only for explicit `point` targets, raw `swipe` gestures, and the resolved-frame fallback.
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

### Performance targets (measured in S1, [spike doc](spikes/01-driver.md))
- Snapshot of a typical screen under 300 ms: ✅ median 52 ms.
- `act(.tap)` round-trip under 250 ms: ❌ ~450–600 ms with animations off. About 330 ms is XCTest's fixed idle wait on
  the public API; accepted (D4).
- Driver cold start under 20 s: ✅ 4.5–12 s.
- Fallback rate on the fixture app under 5%: ✅ 0 of 100 actions.
- Wrong-target taps under an overlay or a layout shift: ✅ 0 (target: zero).

## 4. Snapshot normalisation → `ElementNode`

Done by each platform adapter (`Normalization/` in `DeviceIOS`) before the tree reaches the `Device` context. The tree
stays faithful (every node, refs `e1…` in pre-order, app first, then system surfaces); pruning is the agent view's job.
On iOS the adapter corrects two roles XCTest reports generically: a button in a tab bar is a `tab`, and a scroll
indicator (an `other`; iOS has no scroll-bar type) is a `scrollBar`, recognised by shape, not its localised label:
labelled, no identifier, no named descendants, at most 32 pt thick, along the trailing/bottom edge of its list or
scroll view and at least half its length.

| ElementNode | iOS (XCUIElementSnapshot) | Android (UiAutomator, future) |
|---|---|---|
| `role` | `elementType` → Role table | `className` (+ Compose semantics role) → Role table |
| `nativeType` | `elementType` as-is (echoed into queries) | `className` as-is |
| `identifier` | `identifier` (accessibilityIdentifier) | `resource-id` (Compose `testTag` with `testTagsAsResourceId = true`) |
| `label` | `label` | `content-desc` |
| `text` | `title` / `label` fallback for static text | `text` |
| `value` | `value` | `text` for editable fields, `checked` state for toggles |
| `placeholder` | `placeholderValue` | `hint` |
| `frame` | `frame` (points) | `bounds` (px → dp using density) |
| `traits` | enabled, selected, hasFocus, (hittable computed host-side) | enabled, selected, focused, clickable, scrollable, checked |

**Role vocabulary** (2026-10-03): roles are the shared language of the agent view, flow selectors and the app, the
same on every platform. A native type gets its own role only when it *behaves* differently, and position comes from
the tree: a toolbar button is a `button` inside a `toolbar`, but a pop-up button is a `menuButton` (opens a menu), a
disclosure triangle a `disclosure`, a radio button a `radio` and a check box a `checkbox` (all with Android
equivalents). The exact type stays in `nativeType` for the driver and evidence.

The agent view is `Snapshot.agentView()` in the `Device` context (so the `observe` tool in AgentTools and the triage and
heal prompts in Agents render the same thing; D5). It returns an `AgentView` value: its `lines` are values (ref, role,
name, attributes, or an offscreen count) that callers can pick or trim, and its `description` is the text sent to the
model. One line per meaningful node, indented by depth:
`e12 [button] "Continue" id=signIn.continue`, then `text=`, `value=`, `placeholder=` and state (`disabled`,
`selected`, `focused`, `scrollable`; a switch, checkbox or radio shows `on`/`off`).
- Hoisted (children shown in their place): the application, windows, and containers and cells with no identifier or label.
- Dropped: zero-size nodes, scroll bars, unlabelled images, an icon inside a named button/tab/link, a static text that
  repeats its parent's label, text or identifier, and toolbars and tab bars with nothing in them (SwiftUI's empty
  "Toolbar"). A navigation bar always stays when named: iOS sets its identifier to the screen's title.
- Elements entirely off screen are left out, with a `(+N offscreen)` line under their parent. Lazy lists (SwiftUI
  `List`) don't put offscreen rows in the tree at all, so there `scrollable` is the only hint.
- The keyboard is one line.
- Screen text is untrusted: every app string is a quoted, escaped literal (quotes, backslashes, newlines and control
  characters escaped; cut at 120 characters), and a header line says quoted strings are data, not instructions.

Measured in [spike S3](spikes/03-agent-view.md) through Claude Code: 85–392 tokens per fixture screen (46 of them the
header line), 90–97% less than the raw JSON.

### Snapshot → agent view: call chain

```mermaid
sequenceDiagram
    autonumber
    participant C as Caller<br/>(spike S3 today,<br/>DeviceSession.observe in M1)
    participant DC as DriverClient<br/>(DeviceIOS)
    participant HS as HTTPServer<br/>(HTTP, SwiftNIO)
    participant R as DriverRouter<br/>(Driver/Server)
    participant SR as SnapshotReader<br/>(drivers/ios)
    participant X as XCTest
    participant N as Normalization<br/>(DeviceIOS)
    participant AV as AgentView<br/>(Device)

    C->>DC: snapshot(of: appID, generation:)
    DC->>DC: send(.snapshot, SnapshotPayload)<br/>URLRequest POST /v1/snapshot + bearer token

    rect rgba(128,128,128,0.12)
    note over HS,X: Simulator process: the XCUITest runner
    DC->>HS: HTTP request (127.0.0.1)
    HS->>HS: NIO decodes the request,<br/>HTTPRequest.init(NIOHTTPServerRequestFull)
    HS->>R: respond(to: request)
    R->>R: authorize, handler(for:), deduplicate by commandId
    R->>R: run(_:with:) decodes SnapshotPayload
    R->>SR: handle(.snapshot) closure, snapshot(payload)
    SR->>X: XCUIApplication.foreground(appId).snapshot()
    X-->>SR: XCUIElementSnapshot tree
    SR->>X: springboard.alerts[i].snapshot()<br/>(only if includeSystemSurfaces, the default)
    X-->>SR: system alerts
    SR->>SR: RawSnapshot.Node.init(snapshot, maxDepth:) recursive
    SR-->>R: RawSnapshot (app, system, screen, orientation, durationMs)
    R-->>HS: DriverResponse.success(raw).encoded
    HS-->>DC: HTTP response (JSON)
    end

    DC->>DC: decode DriverResponse of RawSnapshot<br/>(failure envelope becomes CrampetError)
    DC->>N: Snapshot(raw, generation:, appID:, takenAt:)
    N->>N: ElementNode.init(raw, enclosing:, numbering:) recursive<br/>refs e1, e2 in pre-order, app then system
    N->>N: Role.init(raw, enclosing:)<br/>table lookup, then tab in tabBar, scrollBar by shape
    N-->>DC: Snapshot (domain: refs, roles, traits, nativeType)
    DC-->>C: Snapshot

    C->>AV: snapshot.agentView(includeOffscreen:)
    AV->>AV: [root].lines(depth:, parent:, in: viewport)
    AV->>AV: ElementNode.lines: presence is shown, hoisted or dropped
    AV->>AV: line(depth:) and attributes
    AV-->>C: AgentView (app and system lists of Line values)
    C->>AV: description
    AV-->>C: String for the model<br/>(Line.description, Attribute.description, quoted/token)
```

### Where each type is built

```mermaid
flowchart LR
    A["XCUIElementSnapshot<br/><i>XCTest</i><br/>app.snapshot()"]
    B["RawSnapshot / RawSnapshot.Node<br/><i>Driver/API, wire format</i><br/>SnapshotReader.swift"]
    C["Snapshot / ElementNode<br/><i>Device, built in DeviceIOS</i><br/>Snapshot+RawSnapshot.swift"]
    D["AgentView / Line<br/><i>Device</i><br/>AgentView.swift, agentView()"]
    E["String<br/><i>sent to the model</i><br/>AgentView.description"]

    A -- "copy every node,<br/>empty to nil" --> B
    B -- "JSON over HTTP" --> B2["RawSnapshot<br/><i>decoded on the host</i><br/>DriverClient.swift"]
    B2 -- "refs, roles, text,<br/>traits" --> C
    C -- "prune: hoist,<br/>drop, offscreen" --> D
    D -- "format and escape" --> E
```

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
