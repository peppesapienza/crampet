# 05 — Device layer: Interfaces

Part of [05 — Device layer](../05-device-layer.md); read that first for the context.

## 1. Interfaces

```swift
protocol DeviceLifecycle: Sendable {           // iOS: simctl · Android (future): adb/emulator
  associatedtype Recording: DeviceRecording    // a screen recording in progress: file + stop()
  func list() async throws -> [DeviceInfo]
  func boot(_ spec: DeviceSpec) async throws -> DeviceInfo // creates the model when none matches (D66); pins spec.locale (D29), rebooting when it differs
  func deleteCreated() async throws -> [DeviceInfo]        // the devices boot created: `crampet doctor --clean`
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
  func screenFrame(scale: Double) async throws -> DeviceFrame   // one JPEG of the screen, for ScreenFrames (§1.3); default: UNSUPPORTED
}
// XCUITestUIDriver: every method verified on a simulator by UIDriverE2ETests (CRAMPET_E2E=1), 2026-10-05.
// Not on the port: screenshots (DeviceLifecycle's), and animations: the app under test turns them off with a
// launch argument (`-crampetDisableAnimations`; D4), since XCTest has no public API to do it from outside the app.

/// How a run gets its `UIDriver`: builds the platform's driver, starts it on a device (#13).
protocol DriverLauncher: Sendable {                      // iOS: XCUITestDriverLauncher (DriverBuild, then DriverProcess)
  func build() async throws -> URL                         // unless up to date; what `start` launches
  func start(_ driver: URL, on: DeviceID, log: URL, redacting: SecretRedaction) async throws -> any LaunchedDriver
                                                           // returns once it answers; the log hides the secrets XCTest echoes
}
protocol LaunchedDriver: Sendable {
  var ui: any UIDriver { get }
  func hasExited() async -> Bool                           // without being asked to
  func stop() async                                        // and the processes it started, escalating to SIGKILL
}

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
  func swipe(_ direction: ScrollDirection, in container: ElementRef? = nil) async throws -> ActionReport  // the finger's way, through the middle of the container, else of the screen
  func back() async throws -> ActionReport   // taps the `goesBack` button, else presses hardware back (UNSUPPORTED on iOS)
  func fingerprint(of ref: ElementRef) throws -> ElementFingerprint   // latest screen, system surfaces too (§1.2)
  // later: observe(scope:)
}

/// The live mirror's source (D62, §1.3): an AsyncSequence over any UIDriver, polling `screenFrame`.
struct ScreenFrames: AsyncSequence, Sendable {             // Element == DeviceFrame
  init(of driver: some UIDriver, rate: Double = 8, scale: Double = 0.5) throws   // INVALID_ARGS out of range
  init(rate: Double = 8, scale: Double = 0.5, device: @Sendable () async throws -> (any UIDriver)?) throws
                                                           // a driver that isn't up yet; nil ends the stream (see §1.3)
}
struct DeviceFrame: Sendable, Hashable { let jpeg: Data; let size: Size; let capturedAt: Date }   // size in pixels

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
   - scroll into view if needed: a target under the screen's top or bottom bars, or off screen, is dragged clear
     (D63);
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
   - For input (taps, typing) a change is in what the screen shows: elements and their attributes, and whether a
     keyboard shows. Frames and the keyboard's keys don't count, so a layout that only moves isn't an effect. A
     keyboard coming back from minimized lifts the whole form, and a tap the app ignored meanwhile passed with no
     warning (#149).
   - For scrolls, alerts and `hideKeyboard`, anything counts: a scroll only moves things.

Android uses the same pattern: UiAutomator `By.res()` / `By.desc()` / `By.text()` → `UiObject2.click()`.

### 1.2 Element fingerprints

An `ElementFingerprint` records what an element is and where it sits, in selector vocabulary. `InteractionTrace` (M2)
keeps one for the target of every tool call, and synthesis picks selectors from it ([06 §1](../06-agents.md#1-roles)).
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

### 1.3 Screen frames

`ScreenFrames` gives the app's live mirror (D62) a device's screen without the app knowing the driver (boundary 2).
It is an `AsyncSequence` of `DeviceFrame`s (JPEG, pixel size, capture time) in `Device`, over any `UIDriver`, so the
rate logic is written once and an Android driver only has to implement `screenFrame(scale:)`. A driver that can't
answers `UNSUPPORTED`, which is the protocol extension's default, so fakes needn't implement it.

- **Pull to start, drop to stop.** Iterating starts the polling; leaving the loop, cancelling the consuming task or
  dropping the iterator stops it, and nothing is captured before or after. Each iteration is its own stream.
- **Rate and scale.** `rate` is the most frames a second and `scale` is of the screen's pixels, in (0, 1]; anything
  else is `INVALID_ARGS`, not a stream of frames the driver refuses. A capture takes ~100 ms whatever the scale (spike
  \#134), so ~10 fps is the ceiling.
- **Two requests in flight.** Two pollers each start a request every two periods, staggered by one, so together they
  start `rate` a second and a capture longer than that sets the pace. Two in flight give ~9.5 fps against ~7.5 with
  one, because the second hides the round trip. The pollers don't go through `DeviceSession`'s turns: a frame never
  waits for a snapshot, and the driver captures off the main thread, so it never delays one either.
- **Newest wins.** The stream buffers one frame, so a slow consumer sees the latest rather than a queue, and a frame
  captured before one already handed out (the slower of the two requests) is dropped: frames arrive in capture order.
- **A device that comes later.** `init(device:)` takes a closure that is awaited when iteration starts; `nil` ends the
  stream. It is asked again when the driver turns out to be gone, and `nil` then means the driver went away on purpose,
  so the stream ends without an error: that is how `Engine.screenFrames` follows a run session, whose driver may not
  be up yet and stops with the session.
- **A failed frame is skipped** (a timeout, an XCTest exception, a mismatched answer); the poller asks again at its
  next turn. The stream ends only when the consumer stops or the driver is gone: `DRIVER_UNAVAILABLE` five requests in
  a row ends it, throwing that error, while one refused connection under load is skipped like any other failure.

`XCUITestUIDriver.screenFrame(scale:)` is `POST /v1/screen/frame` with the default quality and an `offMain` capture,
timing out after 5 s. A run session's frames come through `Engine.screenFrames(of:)`
([08 §3](../08-interfaces.md#3-engine-public-api-swift-sketch)). Tests: `ScreenFramesTests` (rate, two in flight,
skipping, order, cancellation, a gone driver) over a fake `UIDriver`, and `ScreenFramesE2ETests` and
`EngineRunE2ETests` on a simulator.
