# 08 — Interfaces

> **Map** (read a section, not the file)
> - §1 driver HTTP API (v1) and its commands · §2 MCP tool surface · §3 Engine public API (Swift sketch) · §4 CLI

With an all-Swift core there's no app ⇄ engine wire protocol. The app calls the `Engine` actor (module `CrampetEngine`) directly.
The interfaces that do cross a process boundary are the **driver HTTP API** and the **MCP tool surface**.
This doc also sketches the engine's public Swift API and the CLI.

## 1. Driver HTTP API (v1)

Source of truth: `Sources/Driver/API` (module `CrampetDriver`). Host and iOS driver share these types;
a future Android driver implements the same JSON, checked by contract tests. The driver-side router
(`Sources/Driver/Server`) turns requests into typed handler calls. `Tests/DriverTests` pins the wire format
(`WireFormatTests`) and the router's transport behaviour (`DriverRouterTests`).

- **Transport:** HTTP/1.1 + JSON on `127.0.0.1:<CRAMPET_DRIVER_PORT>`. Every request carries
  `Authorization: Bearer <CRAMPET_DRIVER_TOKEN>`. The host injects both at launch; the variable names are
  `DriverEnvironment.port` / `.token` (passed to xcodebuild with the `TEST_RUNNER_` prefix, which it strips).
- **Encoding:** `JSONEncoder.driver` (sorted keys) and `JSONDecoder.driver`, on both sides.
- **Versioning:** the path prefix `/v1` and `DriverCommands.version`. `GET /v1/health` reports it as
  `protocolVersion`, and the host refuses a driver with a different major version.
- **Capabilities:** a driver needn't implement every command. `DriverRouter` routes only the commands registered
  with `handle`, and `GET /v1/health` lists them in `supportedCommands` (paths, sorted). Hosts learn what a
  driver can do from that list, not by probing.
- **Request envelope (every POST):** `{ "payload": { … } }`. The host never retries a command: one whose outcome
  is unknown (a timeout, a dropped connection) may have run, so the caller looks at the screen again (#167).
- **Response envelope:** `{ "ok": true, "data": { … } }` or `{ "ok": false, "error": { "code", "message", "hint"? } }`
  (`DriverResponse<Result>`, whose `get()` returns the data or throws `DriverError`).
- **Raw answers:** a `DriverRawCommand` (today only `.screenFrame`) answers its bytes as the body, with their own
  `Content-Type` and metadata in `X-Crampet-*` headers, not JSON and base64. Its request is the usual envelope, and a
  failure answers the usual error envelope (`application/json`), so a host tells them apart by `Content-Type`. Auth
  and routing are the same, but a raw command is served off the driver's main actor, so it never waits for a
  command.

### Commands
Each endpoint is a type conforming to `DriverCommand<Payload, Result>` (or `DriverRawCommand<Payload, Result>`, whose
`Result` is a `DriverRawBody`; both refine `DriverEndpoint`), exposed as a static member on the protocol
(the SwiftUI `EnvironmentKey`/`EnvironmentValues` pattern). Call sites name the command with a leading dot, and the
payload and result types are inferred, so a mismatch is a compile error:

```swift
public struct ActCommand: DriverCommand<ActPayload, ActResult> {
  public static let method = HTTPMethod.post
  public static let path = "/v1/act"
  public init() {}
}
extension DriverCommand where Self == ActCommand {
  public static var act: Self { Self() }
}

// host (DeviceIOS)                                  // driver router
let health = try await driver.send(.health)          router.handle(.act) { payload in
let result = try await driver.send(.act, payload)      try await actions.perform(payload) }
```

`DriverCommands.all` lists every command type in the protocol, for tests and docs. It is not what a driver
supports: that's `health.supportedCommands`.

| Command | Method & path | Payload → Result |
|---|---|---|
| `.health` | `GET /v1/health` | `EmptyPayload` → `HealthInfo { protocolVersion, driverVersion, platform, osVersion, deviceName, uptimeMs, supportedCommands }` |
| `.activate` | `POST /v1/app/activate` | `AppPayload { appId }` → `AppStatus { appId, state: unknown \| notRunning \| background \| foreground }` |
| `.appState` | `POST /v1/app/state` | `AppPayload` → `AppStatus` |
| `.snapshot` | `POST /v1/snapshot` | `SnapshotPayload { appId, maxDepth?, includeSystemSurfaces }` → `RawSnapshot { app, system, screen, orientation, durationMs }` |
| `.act` | `POST /v1/act` | `ActPayload` → `ActResult { method: element \| coordinateAtResolvedFrame \| point, resolvedFrame?, matches, durationMs }` |
| `.swipe` | `POST /v1/swipe` | `SwipePayload { from, to, durationMs }` → empty (raw gestures only) |
| `.alert` | `POST /v1/alert` | `AlertPayload { action: get \| accept \| dismiss \| tapButton(label), appId?, timeoutMs }` → `AlertResult { alert: AlertResult.Alert? }`. Alert-style prompts: system (SpringBoard) alerts first, then, with `appId`, that app's alerts and sheets (the system "Save Password?" sheet is presented inside the app's tree; `dismiss` taps "Not Now"). `get` returns `nil` when none shows; the others answer `ALERT_NOT_FOUND`. `accept`/`dismiss` pick a well-known label (Allow/OK…, Don't Allow/Cancel…), else the last/first button. Buttons are the prompt's outermost ones (SwiftUI nests each alert button in another with the same label); two separate buttons with the tapped label answer `TARGET_AMBIGUOUS`. The driver waits for the prompt to settle, taps, and checks that *the same prompt* (same texts, buttons and place) went away; if it's still showing it retries once at that button's frame, and it never touches a different prompt that appears afterwards |
| `.pressButton` | `POST /v1/button` | `ButtonPayload { button: home \| back \| volumeUp \| volumeDown }` → empty. iOS answers `UNSUPPORTED` for `back`, and for volume on a simulator |
| `.screenshot` | `POST /v1/screenshot` | empty → `ScreenshotResult { png }` (base64 in JSON; fallback when `simctl io` isn't suitable) |
| `.screenFrame` | `POST /v1/screen/frame` | `FramePayload { scale, quality, capture: offMain \| mainActor }` → raw `ScreenFrame`: the JPEG as the body (`image/jpeg`), with `X-Crampet-Frame-Width`/`-Height` (pixels), `-Capture`, `-Captured-At` (ms since 1970; the simulator shares the host's clock) and `-Capture-Ms` (the screenshot alone). One frame for the app's live mirror (D62), polled, not streamed. `scale` is of the screen's pixels, in (0, 1], and `quality` in [0, 1]; out of range is `INVALID_ARGS`. A capture takes ~100 ms whatever the scale, so ~10 fps is the ceiling. `offMain` (the default) costs the other commands nothing; `mainActor` is the fallback should a new Xcode break it: at most 2 fps, taken only while no command runs. `offMain` answers `UNSUPPORTED` when XCTest gives no screenshot off the main thread. See [05-device-layer](device-layer/ios.md#frames) |
| `.hideKeyboard` | `POST /v1/keyboard/hide` | `AppPayload { appId }` → empty. Waits (up to 5 s) for the keyboard to settle on screen, then uses its own dismiss key (Hide keyboard), or a Done-style button on its input-accessory bar (a toolbar on top of the keyboard, or up to 24 pt above it: iOS 27 floats SwiftUI's keyboard toolbar 17 pt up); never Return (labelled "Done" with `returnKeyType = .done`), which could submit, nor any other toolbar. Does nothing when there's no keyboard; `KEYBOARD_NOT_READY` when it stays minimized below the screen (as after XCUITest's typing, or with a hardware keyboard; D53); `UNSUPPORTED` when there's no such button |
| `.shutdown` | `POST /v1/shutdown` | empty → empty (ends `testServe()`) |

**Raw snapshots.** `RawSnapshot.Node { elementType, identifier?, label?, title?, value?, placeholder?, frame, isEnabled,
isSelected, hasFocus, children }`. Mapping to Crampet roles, ref allocation and pruning happen on the host, in the
Device context.
- `hasFocus` is keyboard (input) focus: the field that typing goes into, and it alone. The host maps it to the
  `focused` trait, which `inputText` without a selector looks for. On iOS it's the snapshot's `hasKeyboardFocus`,
  not XCTest's `hasFocus`, which is the tvOS focus engine's and never set for an iOS field (#130).
- `elementType` is an `ElementType`: an open set of platform-native type names, encoded as a plain JSON string. On
  iOS the values are `XCUIElement.ElementType` case names (`button`, `secureTextField`, …; constants such as
  `ElementType.button`); on Android they will be class names (`android.widget.Button`).
- Decoders must accept unknown values (a new Xcode or another platform must not break snapshot decoding). A driver
  answers `INVALID_ARGS` for an `ElementQuery.elementType` it doesn't know.
- The host never invents an `elementType`: `ElementQuery.elementType` echoes the value from the snapshot node.

**`/v1/act` body:**
```json
{ "payload": {
    "appId": "dev.crampet.fixtures.sampleapp",
    "target": { "element": { "query": { "elementType": "button", "identifier": "suc.generate" },
                             "expectedFrame": { "x": 24, "y": 612, "width": 342, "height": 50 } } },
    "action": { "tap": {} },
    "timeoutMs": 3000, "maxFrameDrift": 24, "allowCoordinateFallback": true } }
```
- `target` is `{ "element": { query, expectedFrame? } }` or `{ "point": { x, y } }`; the point form is only for explicit
  `point` selectors.
- `query` (`ElementQuery`) is exact-match only: `elementType?`, `identifier?`, `label?`, `text?`, `index?`, ANDed.
  - It needs at least one identity key: `identifier`, `label` or `text`. `elementType` and `index` only narrow; a
    query without a key (e.g. `{ "index": 0 }`) is a positional guess and fails decoding, so the driver answers
    HTTP 400 `INVALID_ARGS`.
  - In Swift the type can't be built without a key: `.identifier("details.close")`, `.label("Pay").type(.button)`,
    `.identifier("row").label("Single-use card").index(1)`. Adapters building from a node's optional fields use the
    failable `ElementQuery(elementType:identifier:label:text:index:)`, which returns `nil` without a key.
- `action` is one of `tap`, `doubleTap`, `longPress { durationMs }`, `typeText { text, replace }`, `clear`,
  `scrollIntoView`.
  - `typeText`/`clear` tap the field (`element.tap()`) until it has keyboard focus itself, tapping again each
    second, then type into it (`element.typeText`), never into whatever field has focus: `NOT_FOCUSED` when it
    doesn't take focus within `timeoutMs` (at least 1 s). `replace` (and `clear`) select all (⌘A) and delete,
    delete any remaining characters one by one, and check the field is empty: `NOT_FOCUSED` when it lost focus,
    `INTERNAL` when it has focus but text is left. Then they wait (up to 3 s) for the keyboard to settle on screen,
    as iOS minimizes it after XCUITest's typing and its return moves the layout (D53, #149). They need an element
    target (a point answers `INVALID_ARGS`).
  - `scrollIntoView` swipes the innermost hittable collection/table/scroll view that already contains the target
    (it exists offscreen), else the largest hittable one (vertical preferred): down first, then back up once the
    visible content stops changing, until the query resolves to one hittable element; `TARGET_NOT_FOUND` otherwise.
  - Before any input the driver checks, in one app snapshot, that nothing but the target and its content is at its
    centre (XCTest's `isHittable` misses some overlays), then that no system alert is showing; otherwise
    `TARGET_NOT_HITTABLE` naming what covers it. The accessibility tree has no z-order (SwiftUI orders it by position),
    so *any* other leaf or control there counts as covering the target, even one that's actually drawn behind it: a
    false refusal is recoverable, a wrong-target tap isn't. The target's content is what the tree puts under it, not
    whatever fits in its frame (a tab's icon fits in a list row, #126), and a navigation bar, tab bar or toolbar covers
    its whole frame. It keeps refusing until `timeoutMs`, so a short-lived overlay (a toast) is simply waited out.
  - A target whose centre is under the bars at the screen's top or bottom edge, or off screen, is scrolled clear
    first (D63): the driver drags its scroll view just far enough, holding at the end so the content doesn't coast,
    at most four times. Any other cover is waited out as above.
  - XCTest failures never pass silently: a failure XCTest records (e.g. tapping an element that vanished) comes
    back as `XCTEST_EXCEPTION` (`NOT_FOCUSED` when it's about focus).
- `timeoutMs` bounds resolution and waiting. XCTest's own wait for the app to go idle after an input is not
  interruptible, so an action can overrun it (see docs/spikes/01-driver.md for the measured cost). `maxFrameDrift` (points) is how far the element may have moved from
  `expectedFrame` before failing with `TARGET_MOVED`. `allowCoordinateFallback: false` disables the resolved-frame
  fallback (the spike uses this to measure the pure element-API success rate).
- Semantics are defined in [05-device-layer §1.1](device-layer/interfaces.md#11-how-an-action-reaches-an-element).

**Errors** (`DriverError.Code`, a closed enum): `APP_NOT_RUNNING`, `TARGET_NOT_FOUND`, `TARGET_AMBIGUOUS`,
`TARGET_MOVED`, `TARGET_NOT_HITTABLE`, `NOT_FOCUSED`, `KEYBOARD_NOT_READY`, `ALERT_NOT_FOUND`, `XCTEST_EXCEPTION`,
`TIMEOUT`, `INVALID_ARGS`, `UNSUPPORTED`, plus the wire-level `UNAUTHORIZED`, `UNKNOWN_COMMAND`, `PROTOCOL_MISMATCH`
and `INTERNAL`. `DriverError` is deliberately separate from `CrampetError` so the protocol module depends only on
Foundation; the DeviceIOS adapter maps one to the other.
- A command outcome, including a `DriverError`, is HTTP 200. Only transport problems use 4xx: `UNAUTHORIZED` (401),
  `UNKNOWN_COMMAND` (404: a method + path this driver hasn't registered, whether or not it's in the protocol), and
  `INVALID_ARGS` (400, e.g. a malformed body).
- `UNSUPPORTED` (200) means the handler exists but can't do this variant, e.g. `act` with `doubleTap` in slice 1.
- The host maps `UNKNOWN_COMMAND` to `DRIVER_PROTOCOL_MISMATCH`; it should check `health.supportedCommands` before
  sending a command a driver may not have.

## 2. MCP tool surface (`AgentTools`)

- Tools: see [06-agents](06-agents.md#2-device-tools-served-by-agenttools); `observe`, `tap`, `long_press`, `fill`,
  `hide_keyboard`, `scroll`, `swipe`, `back`, `handle_alert`, `wait_for`, `screenshot`, `relaunch`, `fill_secret`
  and `finish` exist (`DeviceTools`; `fill_secret` takes a name, never a value, and results are redacted of the
  secrets resolved, boundary 7). Names are snake_case and schemas are strict (`additionalProperties: false`).
  Results are compact text (actions include the settled screen), plus an image content block for `screenshot`. A
  refused action (stale ref, `TARGET_*`, system surface) is an error result (`isError`), not a protocol error.
- Transport: MCP over HTTP at `http://127.0.0.1:<port>/mcp/<sessionId>` with a per-session bearer token, served
  in-process by `AgentToolServer` (the SDK's stateless transport: JSON responses, no SSE; GET is 405). Standalone:
  `crampet mcp` (stdio).
- A tool session is bound to one `DeviceSession`, one Trace, one secret scope and one budget. Its device calls run one
  at a time, in arrival order. Tool calls after the session closes return an error (404).

## 3. Engine public API (Swift, sketch)

```swift
public actor Engine {                                            // module CrampetEngine
  public init(configuration: EngineConfiguration = EngineConfiguration())  // store folder + process env (D44); index opens on first use
  public nonisolated func doctor() -> DoctorRun                    // checks this Mac, not a project; see §4 `doctor`. `.checks()` streams each as it finishes (the app's progress), `.report()` waits for all (the CLI)
  // How agents authenticate (ADR-0012, ADR-0017; 06 Auth): the Agents screen's and `crampet auth`'s use cases. No value holds a key, a token or a secret.
  public nonisolated func agentSignIn(reusing previous: AgentSignIn? = nil, refreshingShell: Bool = false) async -> AgentSignIn   // claude's path and version, the config directory, the agent variables, the key in use, `claude auth status` with the account (two processes, together; none when `previous` has the same claude and directory); no model request
  public nonisolated func agentVariables() async throws -> [AgentSignIn.Variable]   // the agent variables alone, by source: no process, no API key read (`crampet auth env list`)
  public nonisolated func saveAPIKey(_ key: String) async throws   // the Keychain; an agent variable's ANTHROPIC_API_KEY or cloud still comes first
  public nonisolated func removeAPIKey() async throws
  public nonisolated func setClaudePath(_ path: URL?) async throws // settings.json in the store; nil finds `claude` on PATH again
  public nonisolated func setClaudeConfigDirectory(_ directory: URL?) async throws // CLAUDE_CONFIG_DIR; nil is the user's own ~/.claude
  public nonisolated var isolatedClaudeConfigDirectory: URL       // the one to suggest for keeping the user's setup out
  public nonisolated func setAgentVariable(name: String, value: String, isSecret: Bool) async throws  // a secret's value to the Keychain, others to settings.json
  public nonisolated func removeAgentVariable(named name: String) async throws
  public nonisolated func claudeLoginCommand() async throws -> String  // `claude auth login` for the directory, to run in a terminal
  public nonisolated func signInWithClaude() async throws         // `claude auth login`: opens the browser, returns when done; cancel by cancelling the task
  public nonisolated func signOutOfClaude() async throws
  public nonisolated func testAgentSignIn() async throws           // one real request with what a run would use
  public nonisolated func setAgent(_ role: ProjectConfig.AgentRole, program: ProjectConfig.AgentProgram?, model: String?, in project: Project) async throws -> Project  // a role's agent and model in crampet.yaml, rewritten in canonical form (O4)

  // Projects (D45): opening is cheap (reads crampet.yaml, records the root in the index); inspecting runs xcodebuild.
  // A Project is one checkout (root + config as opened); every clone and worktree has the same id (D36).
  public func openProject(at folder: URL) async throws -> Project   // nearest folder holding .crampet, as git finds a repo
  public func initProject(at root: URL, config: ProjectConfig) async throws -> Project  // writes .crampet/crampet.yaml, flows/, .gitignore; config.id is the new UUID (D36)
  public func initProject(at root: URL, scheme: String?, bundleID: String?, device: String?) async throws -> Project  // `crampet init`: inspects, picks the app, then as below
  public func initProject(at root: URL, target: AppTarget, device: String?) async throws -> Project  // a new id, the chosen app (one of inspect's), the device pinned (D49); the app's wizard
  public func recentProjects() async -> [KnownProject]   // the app's recent projects: opened ones whose folder still holds .crampet, newest first
  public func inspect(at root: URL) async throws -> ProjectDescriptor
  public func build(_ project: Project, platform: Platform, force: Bool) async throws -> Build  // the config's target, Xcode's incremental build (D47); runs build through it

  public func flows(_ project: Project) async throws -> [FlowSummary]  // id order, read afresh; FLOW_INVALID when they don't read as a set
  public func flow(_ id: FlowID, in: Project) async throws -> Flow
  public func saveFlow(_ flow: Flow, in: Project) async throws
  public func export(_ id: FlowID, in: Project, format: ExportFormat, platform: Platform) async throws -> String

  public func startAuthoring(_ project: Project, intent: String, env: String?) async throws -> SessionHandle
  public func startRun(_ project: Project, _ request: RunRequest) async throws -> RunHandle  // D51; returns once queued
  public func reply(_ session: SessionID, _ message: UserMessage) async throws   // plan edits, answers, review feedback, approvals
  public func cancel(_ session: SessionID) async                  // returns once the session has ended: driver stopped, `cancelled` logged
  public func screenFrames(of session: SessionID, rate: Double = 8, scale: Double = 0.5) throws -> ScreenFrames  // the live mirror (D62): AsyncSequence of DeviceFrame

  public func simulators() async throws -> [DeviceInfo]           // those a run can pick, for the app's device picker; DEVICE_NOT_FOUND when none
  public func sessions(of: Project, limit: Int = 100) async throws -> [SessionSummary]  // newest first, from the index; running or ended (#150)
  public func events(_ session: SessionID, from seq: Int = 1) async -> AsyncThrowingStream<SessionEntry, Error>  // replay, then live (D51); a past session from its folder in the store
  public static func recordedEvents(inSession folder: URL, from seq: Int = 1) throws -> [SessionEntry]  // a session on disk: past, another engine's, copied
  public func evidence(of session: SessionID) async throws -> SessionEvidence  // its artifacts/ files (path, size, URL), sorted by path (D30)
  public static func snapshot(at url: URL) throws -> Snapshot      // a `.snapshot.json` the run wrote, already redacted (flat, D65)
  public func lastGreenEvidence(of: FlowID, at: StepPath, comparedWith: SessionID) async throws -> LastGreenEvidence?  // the step's snapshot in the last run that passed the flow before that session's; found by step path, not position
  // RunProgress: the fold of a run session's entries that `crampet run` prints and the app shows (apply(_:), flows, outcome)
  public func proposals(_ id: ProjectID) async throws -> [HealProposal]   // history: every checkout's, by identity
  public func accept(_ proposal: ProposalID, in: Project) async throws   // patches that checkout's flow file
  public func reject(_ proposal: ProposalID, reason: String?) async throws

  // Environments (D39–D41): names only, never values.
  public func importEnvironment(from file: URL, into environment: String, project: Project) async throws -> [String]  // into .crampet/env/<name>.env; the names imported
  public func values(of environment: String?, project: Project) async throws -> [ValueSummary]  // name, variable|secret, sources (env var first)
}

public struct EngineConfiguration {      // D44; prints and dumps without `environment`
  let store: URL                         // ~/Library/Application Support/Crampet: crampet.sqlite, sessions, caches
  let environment: [String: String]      // the process env: SECRET_<NAME> and vars (D39, D40)
}                                        // the agent backend joins it with AgentBackend

public struct RunRequest {               // `crampet run`'s options; each defaults to a plain `crampet run` (D51)
  var flows: [FlowID]                    // --flow; with tags, either matches; both empty: every flow
  var tags: [String]                     // --tag
  var environment: String?               // --env (D41)
  var variables: [String: String]        // --var: over the environment's values (D40)
  var locale: DeviceLocale?              // --locale; nil: crampet.yaml's (D29)
  var device: DeviceID?                  // a simulator by id; nil: the model crampet.yaml pins
  var heal: Run.HealMode                 // only .off for now (UNSUPPORTED otherwise)
  var trigger: Run.Trigger               // cli, app, ci
  var artifactsDirectory: URL?           // --artifacts-dir: the session folder is <dir>/<sessionId>/
}

public struct RunHandle {
  let session: SessionID
  let run: RunID                         // in the index only from `runStarted`
  let folder: SessionFiles               // events.ndjson, artifacts/ (Engine's own value: ADR-0015)
  let flows: [FlowID]                    // what it runs, in order
  let skipped: [FlowLibrary.Restriction] // picked, but can't run in the environment (D41)
}

public struct SessionSummary {           // what the index knows of a session, without reading its log
  let id: SessionID
  let kind: Kind                         // .run for now
  let state: SessionState                // an indexed run that is still running is `executing`, or `abandoned` once its writer is gone (ADR-0016)
  let startedAt: Date                    // `runStarted`'s time
  let endedAt: Date?                     // nil while it runs; an abandoned session's is its log's last write
  let run: RunID?
}

public typealias SessionEntry = EventLog<SessionEvent>.Entry   // seq, at, event (D42)

public enum RunOutcome {                 // a run session's verdict: crampet run's exit code, the app's
  case passed, failed, error, cancelled  // cancelled > failed > error (or unfinished) > passed
  init(state: SessionState?, results: [SessionEvent.FlowRecord])
}
```

The app and the CLI build an `Engine` with the default configuration; tests pass a temporary `store` and their own
`environment`.

A project's use cases take the `Project` that `openProject` or `initProject` returned, not its `ProjectID` (D45): the
id is the same in every clone and worktree (D36), so it names the project's history (runs, sessions, proposals), not
a folder. A `Project` is one checkout: its root, and its config as it was opened (open it again to see an edited
`crampet.yaml`); flow files are read afresh on every call. A checkout whose folder no longer holds `.crampet` is
`INVALID_ARGS`. A checkout's root has its symbolic links resolved, so one checkout reached through two paths is one
`Project`. Opening records the project in the index at the folder it was opened in, for the app's recent projects; it's
best effort, so a store that can't be written (a read-only home on CI) doesn't stop a project from opening, and the use
cases that need the row (a run) record it and fail there. Use cases that only touch files run off the actor.

`SessionEvent` is a `Codable` enum, a `LoggedEvent` that redacts its own free text (D43), and is exactly what's
written to `events.ndjson`, one entry per line with its number and time (`EventLog`, D42,
[02 §5.2](02-architecture.md#52-session-folders-and-event-logs)); `from` is that number, counting from 1. Its
payloads are the log's own types (D46): every associated value is labelled, durations are whole milliseconds
(`durationMs`), step paths are `s1/s3` (empty for preconditions), and evidence is named by its path under
`artifacts/`, never embedded. Run sessions' events:

| Case | Payload | Redacted |
|---|---|---|
| `stateChanged` | `state` (`SessionState`: `queued`, `building`, `preparingDevice`, `executing`, then `completed`, `error` or `cancelled`, which end the session at the entry's time; `abandoned` is never logged: a reader derives it), `error?` | error message, hint |
| `runStarted` | `runID`, `projectID`, `setup` (`Run.Setup`), `flows`: `[{id, text}]`, the canonical text of every flow the selection can reach, once (D23, D37) | — |
| `runFlowStarted` | `flowID` | — |
| `runStepStarted` | `path`, `flowID`, `intent` | — |
| `runStepResult` | `step`: `path`, `flowID`, `status`, `durationMs`, `warnings`, `error?` | error, the texts of an answered alert |
| `artifactCreated` | `path` under `artifacts/` (D30) | — |
| `runFlowFinished` | `result`: `flowID`, `status`, `durationMs`, `stoppedAt?`, `error?`, `appState?` | error |
| `log` | `level` (`debug`, `info`, `warning`, `error`), `message` | message |

**Run sessions (D51).** `startRun` checks what it's asked for before anything starts, and throws without leaving a
session: an unknown flow, tag or environment, a flow named by id that can't run in the environment, a `${vars.…}`
without a value, or nothing to run (`INVALID_ARGS`); a `crampet.yaml` that pins no device (`CONFIG_INVALID`); the
flows not reading as a set (`FLOW_INVALID`); a heal mode other than `off` (`UNSUPPORTED`); an index or log that can't
be written (`STORAGE_FAILED`, recording the project's row first, which a run needs). It then opens the session's log,
redacting the value of every secret the run's environment has, logs `queued` and a `log` line per skipped flow, and
returns while the session goes on by itself:

1. `building`: the app, through `build` (D47), and the driver, side by side. The driver is built from the sources
   `doctor` reports (`DriverBuild.locateSources()`, D55), through Device's
   `DriverLauncher` port (`XCUITestDriverLauncher`). The simulator boots meanwhile: it needs neither build.
2. `preparingDevice`: boot the simulator in the run's locale (D29), install the app, start the driver, whose
   output is `artifacts/driver.log`, with the run's secrets redacted (XCTest logs what it types; #128).
3. `runStarted`, and the run's row in the index, now that its setup is known: device, OS, locale, the build's
   fingerprint. A build, device or driver that fails before this ends the session `error`, with no run in the index.
4. `executing`: each flow on a new `DeviceSession`, through `Runner`. Its steps are logged as they start and
   finish; when it ends, its evidence is written (D30, `artifactCreated` for each file), then `runFlowFinished`,
   then its result in the index. A driver that exits during a flow ends the run `error` after that flow.
5. The terminal `stateChanged`, then the run's end in the index at the entry's time. The driver is stopped first,
   whether the run completed, failed or was cancelled, and the cleanup ignores the cancellation, so it gets its
   shutdown request and grace period (`RunningProcess.stopEscalating`).

`events` replays the log from `from`, then follows it live, each entry once and in order; the stream ends once the
session has, its index rows written, so a caller can read the results as soon as it ends. A session this engine
started is followed live. Any other is a session of the index: the index finds its run, and the stream serves the log
from the session's folder in the store, polling it while the session is still running (a `crampet run` in another
process) and ending after the terminal entry. A session in neither ends the stream with `INVALID_ARGS`, and so does
the app's `SessionReplay` for an id it has no folder for. A run is indexed from `runStarted`, so `sessions(of:)` lists
neither a session that failed before its device was ready nor one whose log is outside the store (`--artifacts-dir`;
`recordedEvents(inSession:)` reads that folder). A run whose process died leaves a log without a terminal entry and
the index's row `running`; its writer's lock (`session.lock`, ADR-0016) is then free, and `sessions(of:)` lists it
`abandoned` (`endedAt` is the log's last write) and a followed `events` stream ends with a last `stateChanged(abandoned)`
entry numbered after the log's, which is never written. A session folder without a lock (older than the lock) is
abandoned once its log hasn't been written to for an hour. `cancel` stops the work and returns when the session has ended `cancelled`: the
flow that was running has no result, those before it keep theirs.

**Device frames (D62).** `screenFrames(of:rate:scale:)` is how the app follows a session's device: an
`AsyncSequence` of `DeviceFrame`s (JPEG, pixel size, capture time), the session's `ScreenFrames`
([05 §1.3](device-layer/interfaces.md#13-screen-frames)) behind a lookup. It throws `INVALID_ARGS` for a session this
engine didn't start and for a `rate` or `scale` out of range. It runs only while it is iterated: nothing is captured
before, and leaving the loop or cancelling its task stops it. Iterating before the driver is up (`building`,
`preparingDevice`) waits for it; the sequence ends, without an error, once the session has ended and its driver
stopped, or at once for a session that ended without a device. A frame that fails is skipped, and a driver that
vanishes while the session is still using it ends the sequence with `DRIVER_UNAVAILABLE`. Frames bypass the event log:
they are not events, and they are not recorded (the session's video is #135).

The index's rows for a run can be rebuilt from these alone: `runStarted` and the terminal `stateChanged` give the
`runs` row, `runStepResult` and `runFlowFinished` a result with its steps, and `runStarted`'s texts the version of
every flow that ran. Authoring and heal sessions add their events with those sessions: `planProposed`,
`traceObserve`, `traceAction`, `traceStepBoundary`, `agentNote`, `agentQuestion`, `healTriaged`, `healProposed`,
`costUpdated`.

## 4. CLI (`crampet`)

```text
crampet doctor [--clean]                # Xcode, simulators, claude CLI + version, API key or Claude login, driver buildable; --clean deletes the simulators runs created (D66)
crampet init [path] [--scheme s] [--bundle-id b] [--device model]  # inspect, then write .crampet/ (D49)
crampet inspect [path]                  # the ProjectDescriptor: kind, apps, evidence
crampet build [--platform ios] [--force] [--project p]   # the app's path and fingerprint (D47)
crampet run [--flow id…] [--tag t…] [--env staging] [--var NAME=value…] [--locale de_DE] [--device-id udid] [--heal off|propose|auto] [--ci] [--artifacts-dir d] [--project p]  # --junit f: M5
crampet author "<intent>" [--env staging] [--model m]  # interactive in terminal: plan review, questions, approve
crampet heal <run-id> [--flow id] [--model m]          # re-triage/heal a past failure
crampet proposals [list|show|accept|reject] …
crampet export <flow-id> --maestro [--platform ios] [--out f]
crampet mcp                                        # stdio MCP server exposing device tools
crampet env import <file> --env <name> [--project p]   # merge a dotenv file into .crampet/env/<name>.env; prints the names
crampet env list [--env <name>] [--project p]          # vars and secrets, and where each comes from (env var / file), never values
crampet auth [status] [--check]                        # what agents would sign in with, in order; --check sends one request
crampet auth login | logout                            # Claude Code's own browser sign-in, in the config directory
crampet auth config-dir [dir | --default | --isolated] # show or choose CLAUDE_CONFIG_DIR (default: your own ~/.claude)
crampet auth env [list] | set NAME=value… [--secret] | unset NAME…   # the agents' variables; --secret alone asks for the value, unechoed
```

`auth` shows and changes what the app's Agents screen does (ADR-0017). Agents use the first that's set up: the agent
variables (Bedrock or Vertex, else `ANTHROPIC_API_KEY`), the Keychain's API key, then the Claude login. `auth env`
lists each variable with where it comes from (login shell, set in Crampet, this command's environment) and never a
secret's value.

`env` works on the project `--project` (by default the current directory) is in: the nearest folder, it or a
parent, holding `.crampet`, as git finds a repository. `--env` names an environment `crampet.yaml` declares. A
variable is looked up in the env var `NAME`, then `.crampet/env/<name>.env`; a secret in `SECRET_NAME`, then
`SECRET_NAME=…` in the same file (D39, D40). `import` takes a dotenv file named the same way (a pipeline's env file
imports as it is), skips empty values, which count as unset, and fails without importing anything when a name isn't
one the environment declares. It writes the file owner-only and gitignored. `list` without `--env` shows only the
`SECRET_<NAME>` env vars.

`doctor --clean` first deletes the simulators runs created for a project's model and OS (D66: those named
`Crampet …`), then checks as usual. `doctor` checks, in this order: the selected Xcode (27 or later), the available iOS simulators and their runtimes,
where CrampetDriver is and why there (`DriverBuild.locateSources()`, D55: `CRAMPET_DRIVER_SOURCES`, next to the
executable, or the checkout), then the driver: from sources it's built (a cache hit after the first time,
`DriverBuild`); an install's built driver is checked against the selected Xcode instead (`DriverProducts`), a
mismatch being a warning (`!`) that doesn't change the exit code (D55, #138). Then the
`claude` CLI and its version, and the agents' sign-in. The sign-in is the authentication a run would use (ADR-0012):
the agent variables (Bedrock or Vertex, else `ANTHROPIC_API_KEY`), else the API key the app saved in the Keychain, else
the Claude login in the config directory (`~/.claude` unless another is chosen: ADR-0017), and it's checked with one real,
minimal request (a one-word answer from Haiku), since `claude auth status` can report a login that has expired (S5).
Each failed check has a hint: the command to sign in, how to select Xcode, the driver's build log. A check that
depends on a failed one is skipped (no Xcode: no simulator or driver check; no driver found: no driver check).
`DoctorReport` marks each check as needed by every run or only by agents (`author`, healing). `doctor` exits `2` when
a check runs need fails; agent checks show their failure but don't change the exit code, since `run --heal off` needs
no LLM (boundary 4). The `claude` version is reported, not checked against a minimum, until O3 pins one. Probing
stays in the adapter that owns each tool (DeviceIOS: `Xcode`, `SimctlLifecycle`, `DriverBuild`; Agents:
`ClaudeCodeCLI.version()`, `checkAuthentication()`); `Engine` only decides what passes and what to say.

`inspect` and `init` look at the folder `path` (by default the current directory) itself, the app's repository root.
`inspect` prints the kind of project, the apps its schemes build (scheme, container, bundle id, configuration) and
what the inspector saw; a kind Crampet can't test is reported with the reason and exits `0`. `init` refuses a folder
that's already a project before asking `xcodebuild` anything, inspects it while listing the simulators, then writes
`.crampet/crampet.yaml` with a new `project.id` (D36), the app and the device, creates `.crampet/flows/` and a
`.crampet/.gitignore` that ignores `local/` and `env/*.env`. It picks the only app, or the one `--scheme` and
`--bundle-id` narrow it to; several or none left is `INVALID_ARGS`, listing the apps. The device is pinned with its
OS's major version (D49, D66: `os: "27"`): the `--device` model, by default the newest iPhone (on the newest iOS an iPhone simulator has, the
latest generation's base model: `iPhone 18` before `iPhone 18 Pro`), on the newest iOS it's available with
(`[DeviceInfo].newest(model:)` in DeviceIOS). An unsupported project, a folder that's already a project, or no
matching simulator exits `2`.

`build` builds the target `crampet.yaml` names for `--platform` in the project `--project` is in (found as `env`
finds it) through `BuildStrategy`, as a run does: Xcode's incremental build, in a DerivedData kept per checkout, so
a build with nothing to do takes about a second (D47); `--force` builds from clean. It prints the copy of the `.app`
the build handed out (D48), the build's fingerprint (a hash of the app: it changes only when the app does) and how
long it took. Xcode doesn't report whether it rebuilt anything, so neither does `build`: an unchanged fingerprint
says the app is the same. A failed build exits `2`, with the build log's path in the hint.

`run` runs the flows of the project `--project` is in (found as `env` finds it); each option is one of
`RunRequest`'s (D51), so the CLI only parses them, calls `startRun`, and prints the session's events as `events`
streams them. It selects the flows with one of the `--flow` ids or one of the `--tag`s (all flows without either);
an unknown id or tag is an error ([04 The project's flows](04-flow-format.md#the-projects-flows)).
`--env` names an environment `crampet.yaml` declares; without it the run has none. Flows that can't run in the
environment are skipped, or, named with `--flow`, an error. `${vars.…}` come from `--var`, then the env var, then
`.crampet/env/<name>.env`, and every one the selected flows use must have a value before the run starts (D40, D41;
[04 Environments](04-flow-format.md#environments-d40-d41)); a later `--var` for the same name wins. These errors exit
with `2`, before anything is built. `--locale` sets the simulator's language and region for this run (D29),
`--device-id` runs on that simulator instead of the model `crampet.yaml` pins (D54); without it, a run with no
simulator of that model and OS creates one (D66), `--ci` records the run's trigger
as `ci`, and `--artifacts-dir` puts the session's folder (`events.ndjson`, `artifacts/`) in `<dir>/<sessionId>/`
instead of the store. `--heal` takes only `off` for now, its default even with `--ci` until healing exists (`propose`
is CI's default then, Q5); the run needs no API key and never calls an agent (boundary 4).

It prints a line as the session builds and prepares the simulator, the device, OS, locale and app fingerprint once
the run has started, then each flow's steps as they finish (status, path, intent, duration, then warnings or the
error) and how the flow ended; of the log's lines, only warnings and errors (info lines, such as a skipped flow,
are the summary's). The summary gives the counts (passed, failed, errored, stopped, skipped, not run), each flow that
didn't pass with the step it stopped at, its error and the full paths of the evidence where it stopped
(`divergence.png`, `divergence.snapshot.json`, `crash.ips`, D30, told apart by `EvidenceFile.Kind`) and its folder
of step snapshots, the flow a cancel or an error stopped midway and its step, the skipped flows with why
(`RunHandle.skipped`), the flows a cancelled or failed run didn't get to, and the session's folder. A session that
ended `error` (a build, the simulator, the driver) also prints its error and hint on stderr, and so does a log that
couldn't be read to its end, after the summary of what was read. Output is line-buffered, so a CI log shows each
line as it's printed. Ctrl-C cancels the run through `Engine.cancel`, which stops the driver (with its shutdown
request) and everything it started and logs `cancelled`; the summary still prints.

`run`'s exit code is its `RunOutcome` (Engine, from the session's state and flow results, so the app shows the
same verdict): `130` cancelled (as a shell reports an interrupt); else `1` a flow failed; else `2` the run couldn't
start, ended `error` or didn't end, or a flow couldn't go on (`RunResult.Status.error`: the device or the driver);
else `0`. A failure wins over an error, so a driver crash after a failed flow doesn't hide the failure. Skipped
flows don't count.

Ctrl-C stops any command: `main` runs it as a task the first Ctrl-C cancels, so it stops its child processes in
order (`ProcessRunner` starts each in a process group of its own, which a terminal's SIGINT doesn't reach), and
exits `130`. A second Ctrl-C quits at once, leaving what's still running.

Exit codes: `0` ok, `1` test failures, `2` environment/config error, `3` passed after auto-heal (changes pending),
`130` stopped by Ctrl-C.
