# 08 — Interfaces

> **Map** (read a section, not the file)
> - §1 driver HTTP API (v1) and its commands · §2 MCP tool surface · §3 Engine public API · §4 CLI

There's no app ⇄ engine wire protocol: the app and the CLI link `Engine` (the `engine` crate) and call it directly.
The interfaces that do cross a process boundary are the **driver HTTP API** and the **MCP tool surface**.
This doc also covers what the engine's API and the CLI promise across calls. Signatures, fields and options are
in the code, whose doc comments are the reference: this doc doesn't copy them.

## 1. Driver HTTP API (v1)

Source of truth: the host's types are `crates/driver-api`; the iOS driver's are
`drivers/ios/CrampetDriverCore/Sources/CrampetDriverCore/API`, with the router that turns requests into typed handler
calls beside them (`Server/`), and a future Android driver implements the same JSON.

**The contract both sides test against** is [`contracts/driver/`](../contracts/driver/README.md): a request and a
response for each command, an envelope for each error code and the requests a driver must refuse, as exact bytes.
The driver's `DriverContractTests` and `crates/driver-api/tests/contract.rs` each decode every file and re-encode it
to the same bytes; the Android driver (M10) will read the same files.

- **Transport:** HTTP/1.1 + JSON on `127.0.0.1:<CRAMPET_DRIVER_PORT>`. Every request carries
  `Authorization: Bearer <CRAMPET_DRIVER_TOKEN>`. The host injects both at launch; the variable names are
  `DriverEnvironment.port` / `.token` in the driver (passed to xcodebuild with the `TEST_RUNNER_` prefix, which it strips).
- **Encoding:** JSON with sorted keys, escaped and numbered as the contract's files are, on both sides.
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
Each endpoint is a command type naming its method, path, payload and result, `client.send(ActCommand, payload, …)`
on the host and `router.handle(.act) { … }` in the driver, so a payload or result of the wrong type is a compile
error. The commands, their payloads and results are in `crates/driver-api/src/commands.rs`, and the contract's files
pin their JSON. What each must do, in any driver:

| Command | Path | Contract |
|---|---|---|
| `.health` | `GET /v1/health` | The protocol version and `supportedCommands` (above), the device and the driver's uptime |
| `.activate`, `.appState` | `POST /v1/app/activate`, `/v1/app/state` | Bring the app to the foreground, or report its state (`unknown`, `notRunning`, `background`, `foreground`) |
| `.snapshot` | `POST /v1/snapshot` | The app's raw tree and, when asked, the system surfaces (alerts, keyboard): see Raw snapshots |
| `.act` | `POST /v1/act` | Find one element by identity and act on it in the same request: see below |
| `.swipe` | `POST /v1/swipe` | A raw gesture between two points; never aimed at an element |
| `.alert` | `POST /v1/alert` | Alert-style prompts: system (SpringBoard) alerts first, then, with `appId`, that app's alerts and sheets (the system "Save Password?" sheet is presented inside the app's tree; `dismiss` taps "Not Now"). `get` returns `nil` when none shows; the others answer `ALERT_NOT_FOUND`. `accept`/`dismiss` pick a well-known label (Allow/OK…, Don't Allow/Cancel…), else the last/first button. Buttons are the prompt's outermost ones (SwiftUI nests each alert button in another with the same label); two separate buttons with the tapped label answer `TARGET_AMBIGUOUS`. The driver waits for the prompt to settle, taps, and checks that *the same prompt* (same texts, buttons and place) went away; if it's still showing it retries once at that button's frame, and it never touches a different prompt that appears afterwards |
| `.pressButton` | `POST /v1/button` | iOS answers `UNSUPPORTED` for `back`, and for volume on a simulator |
| `.screenshot` | `POST /v1/screenshot` | A PNG in JSON, the fallback when `simctl io` isn't suitable |
| `.screenFrame` | `POST /v1/screen/frame` | One JPEG for the app's live mirror (D62), polled, not streamed: answered raw, its size and capture time in `X-Crampet-Frame-*` headers (`ScreenFrame`; the simulator shares the host's clock). `scale` out of (0, 1] or `quality` out of [0, 1] is `INVALID_ARGS`. A capture takes ~100 ms whatever the scale, so ~10 fps is the ceiling. `offMain` (the default) costs the other commands nothing; `mainActor` is the fallback should a new Xcode break it: at most 2 fps, taken only while no command runs. `offMain` answers `UNSUPPORTED` when XCTest gives no screenshot off the main thread. See [05-device-layer](device-layer/ios.md#frames) |
| `.hideKeyboard` | `POST /v1/keyboard/hide` | Waits (up to 5 s) for the keyboard to settle on screen, then uses its own dismiss key (Hide keyboard), or a Done-style button on its input-accessory bar (a toolbar on top of the keyboard, or up to 24 pt above it: iOS 27 floats SwiftUI's keyboard toolbar 17 pt up); never Return (labelled "Done" with `returnKeyType = .done`), which could submit, nor any other toolbar. Does nothing when there's no keyboard; `KEYBOARD_NOT_READY` when it stays minimized below the screen (as after XCUITest's typing, or with a hardware keyboard; D53); `UNSUPPORTED` when there's no such button |
| `.shutdown` | `POST /v1/shutdown` | Ends `testServe()` |

**Raw snapshots** (`RawSnapshot`). Mapping to Crampet roles, ref allocation and pruning happen on the host, in the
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

**`/v1/act`** (`ActPayload`), for example:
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
  - Neither end can build the type without a key: its constructors start from an identity key, and the one that
    takes a node's optional fields returns nothing without one.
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

**Errors** (`DriverError`'s code, a closed enum in `crates/driver-api/src/envelope.rs`). `DriverError` is
deliberately separate from `CrampetError`, which belongs to the host; the driver's client maps one to the other.
- A command outcome, including a `DriverError`, is HTTP 200. Only transport problems use 4xx: `UNAUTHORIZED` (401),
  `UNKNOWN_COMMAND` (404: a method + path this driver hasn't registered, whether or not it's in the protocol), and
  `INVALID_ARGS` (400, e.g. a malformed body).
- `UNSUPPORTED` (200) means the handler exists but can't do this variant, e.g. `act` with `doubleTap` in slice 1.
- The host maps `UNKNOWN_COMMAND` to `DRIVER_PROTOCOL_MISMATCH`; it should check `health.supportedCommands` before
  sending a command a driver may not have.

## 2. MCP tool surface (`agent-tools`)

- Tools: `DeviceTools` (`crates/agent-tools/src/tools`); what each does is in
  [06-agents](06-agents.md#2-device-tools-served-by-agent-tools). Names are snake_case and schemas are strict
  (`additionalProperties: false`). `fill_secret` takes a name, never a value, and results are redacted of the secrets
  resolved (boundary 7). Results are compact text (actions include the settled screen), plus an image content block
  for `screenshot`, which is refused while the element tree shows a resolved secret. A refused action (stale ref, `TARGET_*`, system surface, a dangerous label's
  `CONFIRMATION_REQUIRED`, a spent budget's `BUDGET_EXCEEDED`) is an error result (`isError`), not a protocol error.
  Screens come wrapped in `<untrusted-screen>` lines ([06 §2](06-agents.md#2-device-tools-served-by-agent-tools)).
- Transport: MCP over HTTP at `http://127.0.0.1:<port>/mcp/<sessionId>` with a per-session bearer token, served
  in-process by `AgentToolServer` (`rmcp`'s stateless transport: JSON responses, no SSE; GET is 405).
- A tool session is bound to one `DeviceSession` and one `SecretScope` (`DeviceTools`, optionally with a
  `TraceRecorder` on that scope, served by `AgentToolServer`, which redacts every
  tool's result through the scope and, given a `ToolBudget`, refuses calls past it). `ask_user` and `finish` end the
  turn: the host reads how with `DeviceTools::take_turn_end`. A heal session serves `DeviceTools::heal_tools`
  instead, whose turn ends are `propose_patch` and `report_unreachable`. Its device calls run one at a time, in arrival order. Tool calls after the session closes return an error (404).

## 3. Engine public API

The API is the public methods of `Engine`, one module per area in `crates/engine/src` (`projects`, `flows`,
`builds`, `runs`, `authoring`, `heal`, `sessions`, `evidence`, `frames`, `devices`, `device_workbench`, `environments`,
`doctor`, `agents`), with the values they take and return beside them (`EngineConfiguration`, `RunRequest`,
`RunHandle`, `SessionSummary`, `SessionEvent`, `RunOutcome`). This section is what spans several of them.

The app and the CLI build an `Engine` with the default configuration (D44: the store folder and the process
environment); tests pass a temporary `store` and their own `environment`.

A project's use cases take the `Project` that `open_project` or `init_project` returned, not its `ProjectID` (D45): the
id is the same in every clone and worktree (D36), so it names the project's history (runs, sessions, proposals), not
a folder. A `Project` is one checkout: its root, and its config as it was opened. The use cases that depend on the config
(`start_run`, `start_authoring`, `open_device`, `build`, the environment calls) read `crampet.yaml` again when they start,
so an edit needs no reopening and there's no file watcher (D45); a file that doesn't read fails only that call with
`CONFIG_INVALID` and works again once fixed. `Engine::reload` returns the project with the config read now, for a caller
that shows config-derived info. Flow files are read afresh on every call. A checkout whose folder no longer holds `.crampet` is
`INVALID_ARGS`. A checkout's root has its symbolic links resolved, so one checkout reached through two paths is one
`Project`. Opening records the project in the index at the folder it was opened in, for the app's recent projects; it's
best effort, so a store that can't be written (a read-only home on CI) doesn't stop a project from opening, and the use
cases that need the row (a run) record it and fail there.

`SessionEvent` is exactly what's written to `events.ndjson`, one entry per line with its number and time (`EventLog`,
D42, [02 §5.2](02-architecture.md#52-session-folders-and-event-logs)); `from` is that number, counting from 1. Its
payloads are the log's own types (D46) and it redacts its own free text (D43): the type documents each case and what
it redacts. `abandoned` is never logged: a reader derives it (ADR-0016).

**Run sessions (D51).** `start_run` checks what it's asked for before anything starts, and throws without leaving a
session (its doc comment lists the errors). It then opens the session's log, redacting the value of every secret
the run's environment has, logs `queued` and `runSelected` (the flows it runs, in order, and those it skips because
they can't run in its environment, with why, D41), and returns while the session goes on by itself:

1. `building`: the app, through `build` (D47), and the driver, side by side. The driver is built from the sources
   `doctor` reports (`DriverSources::locate`, D55), through `device`'s `DriverLauncher` port
   (`XcuiTestDriverLauncher`). The simulator boots meanwhile: it needs neither build. The driver starts as soon as
   its own products and the booted simulator are there, so it comes up while the app is still building and
   installing: it needs the simulator, not the app (#360). `building` still ends when both builds do.
2. `preparingDevice`: the boot in the run's locale (D29), the app's install and the driver's start run to their end,
   the driver's output going to `artifacts/driver.log` with the run's secrets redacted (XCTest logs what it types;
   #128). Several can fail: the error reported is the first in the order app build, driver build, boot, install,
   driver start. A simulator another session is using ends the run at once, in `building`, whatever the builds are
   doing ([one session per simulator](device-layer/ios.md#one-session-per-simulator)). Whatever fails or is
   cancelled, a driver already up or starting is stopped with its process tree. The simulator's settings (system
   prompts, the keyboard) aren't written here but by each flow's setup, as a flow chooses its prompts.
3. `runStarted`, and the run's row in the index, now that its setup is known: device, OS, locale, the build's
   fingerprint. A build, device or driver that fails before this ends the session `error`, with no run in the index.
4. `executing`: each flow on a new `DeviceSession`, through `Runner`. Its steps are logged as they start and
   finish; when it ends, its evidence is written (D30, `artifactCreated` for each file), then `runFlowFinished`,
   then its result in the index. A driver that stops during a flow (its process exits, or it can't be reached) costs
   that flow, which is an `error`: the driver is started again, in the background service when it ran there, with a
   log of its own (`driver-2.log`, …), and the flows left run. A `log` warning records it. After 3 restarts in a run
   the next stop ends it `error` with `DRIVER_UNAVAILABLE`, and so does a restart that fails, with its own error
   (D86).

   With retries (`RunRequest::retries`, else `defaults.retries`; D85), a `failed` flow runs again at once, up to that
   many times: the app is reinstalled, then the attempt is logged as a flow of its own (`runFlowStarted` …
   `runFlowFinished` with the same id), with its evidence in `<flow-id>@<attempt>` (D30) and its own result in the
   index. An attempt that passes after a failed one is `flaky`. An `error` isn't retried.
5. The terminal `stateChanged`, then the run's end in the index at the entry's time. The driver is stopped first,
   whether the run completed, failed or was cancelled, and the cleanup ignores the cancellation, so it gets its
   shutdown request and grace period (`stop_escalating`). A `completed` run with `RunRequest::keeps_driver` leaves
   it running instead, for the next such run on that simulator
   ([how](device-layer/interfaces.md#a-driver-kept-between-runs)): in this process (ADR-0019), where
   `Engine::shutdown` stops it, or in the background service (ADR-0020).

`events` replays the log from `from`, then follows it live, each entry once and in order; the stream ends once the
session has, its index rows written, so a caller can read the results as soon as it ends. A session this engine
started is followed live until it ends; the engine then lets go of the session, and of the secret values its log
redacted, keeping only its folder (for its last 256 sessions), so `events` replays its log from there and ends, even
one the index doesn't have (#121). A session whose terminal entry couldn't be written is kept, so its replay ends
rather than reading as abandoned. Any other is a session of the index: the index finds its run, and the stream serves the log
from the session's folder in the store, polling it while the session is still running (a `crampet run` in another
process) and ending after the terminal entry. A session in neither ends the stream with `INVALID_ARGS`, and so does
the app's session replay for an id it has no folder for. A run is indexed from `runStarted`, so `sessions` lists
neither a session that failed before its device was ready nor one whose log is outside the store (`--artifacts-dir`;
`Engine::recorded_events` reads that folder). A run whose process died leaves a log without a terminal entry and
the index's row `running`; its writer's lock (`session.lock`, ADR-0016) is then free, and `sessions` lists it
`abandoned` (`endedAt` is the log's last write) and a followed `events` stream ends with a last `stateChanged(abandoned)`
entry numbered after the log's, which is never written. A session folder without a lock (older than the lock) is
abandoned once its log hasn't been written to for an hour. `cancel` stops the work and returns when the session has ended `cancelled`: the
flow that was running has no result, those before it keep theirs. On a session that has ended, or one this engine
didn't start, it does nothing.

**Authoring sessions (D50, #34).** `start_authoring` checks what it's asked for first, as `start_run` does (an empty
intent, an unknown environment, a flow id that's malformed or taken, no `claude`: its doc comment lists them), opens
the session's log redacting the environment's secrets, logs `authoringStarted` and `planning`, and returns while the
session goes on by itself through the states of [03](03-domain-model.md#authoring-session-authoring--authoringsession),
each an `authoringStateChanged`. The saved flow's id is the request's, or `authored.<the intent's first words>`,
numbered past the project's ids; the session never replaces a flow. In the four states that wait
(`AuthoringState::awaits_reply`), the session does nothing until `reply`, which returns once the reply is logged (`save`
once the flow is written) and throws `INVALID_ARGS`, changing nothing, for a reply the state doesn't take, an edited
plan that breaks `Plan`'s invariants or a confirmation with nothing to confirm. The log has the plan whole at each
proposal and edit (D52), for the Planner, the Operator and the Synthesiser pass the model as `system/init` resolved it
(`agentStarted`, D12) and what each `claude` invocation spent (`agentSpent`), the Operator's words (`agentSaid`), the
trace as it's recorded (`traceAction`, `traceStepMarked` with the checks the step made in words, `traceFinished`; the whole trace,
screens included, is the session folder's `trace.json`), after the actions logged together a picture of the screen
the last one left (`artifactCreated` of `walk~screens/<NNN>.jpg`, a folder no flow's evidence can take; none once a later
call has moved the device on, or while a secret is on screen), the question with the dangerous labels its own turn was refused
(`questionAsked.confirms`), the deterministic draft the Synthesiser pass reviewed (`draftReviewed`, not logged when
the pass fails), each draft's canonical text, each verification run's result and evidence (`draftVerified`, run `run` of `runs`, the
first failure the last), and where the
flow was saved. The device, the driver's log and `screen_frames` are a run's. An agent's, the device's or the
verification's failure ends the session `failed`, its error on the state change; `cancel` ends it `cancelled`. Either
way the driver and the tool server are stopped and the end is logged, ignoring the cancellation; a cancel during
`save` waits for it, so a written flow always ends the session `done`. Rejecting the recording relaunches the app
where the reused flows leave it and records the walk again. The index doesn't
list authoring sessions yet: `sessions` shows runs only, and an ended authoring session is replayed from its
folder through `events` while this engine remembers it.

**Heal sessions (ADR-0021).** `heal_requests` says what a finished run has to heal, a `HealRequest` per cause: the
failures at the same step of the same flow file, rebuilt from the run's log and evidence. A retried flow counts once,
by its verdict and its last attempt's evidence, so a flaky one needs no heal. A request carries what a reproduction
needs (environment, locale and, set by the caller, variables, device and `KeepsDriver`). After a run, a caller asks
`automatic_heal_requests`, which gives none when the run's heal mode is `off` or it was cancelled; an explicit
`crampet heal` asks `heal_requests`. A run given `--artifacts-dir` can be healed only by the engine that ran it, which
knows its folder. `start_heal` checks a request first,
as `start_run` does: the run has that failure, and the failed flow and every flow it calls read as they did in the
run, else `INVALID_ARGS` says to run the flow again. It opens the session's log, records the heal and returns while
the session goes on by itself through the states of [03](03-domain-model.md#heal-session-healing--healsession); its id
is its proposal's. Heal sessions run one after another. No flow file is written.

A session logs `healStarted` (the cause), then a `healStateChanged` for each state; the terminal one ends it, after
the proposal is stored, and carries the `error` of a `failed` or `environmentIssue` session. A proposal that can't be
stored ends it `failed`. Between them: `healClassified` (the rules), `healFlowRun` (each run of the failed flow;
`attempt` 1 is the reproduction, and `defaults.retries` doesn't apply) and `healReproduced`, `healTriaged`,
`healRepaired` (the flow before and after, and why), `healVerified` or `healVerificationFailed`, `healUnreachable`,
`healNeedsHuman`, and the agents' `agentStarted`, `agentSaid` and `agentSpent` as in authoring. A run's evidence is in
`artifacts/<flow-id>/`, each later one's in `artifacts/<flow-id>@<attempt>/` (D30); the verification runs take a
screenshot of every step. Secrets are redacted in the events, the screens and what the agents are given, and a repair
that would write one into a flow is refused. The agents' budget is the healer's, over the whole session: once it's
spent, or its time is up, the session ends `needsHuman`. `cancel` stops the agent, its tools and the driver, and makes
no proposal.

A cause the rules decide (a crash) needs no agent: its session ends at once, with no `claude` and no sign-in. For
any other, `start_heal` is `AGENT_BACKEND_UNAVAILABLE` when `claude` can't be found. The Healer's actions are logged
as its trace, as in authoring. Tests script the agents through `HealingAdapters`.

`promote_fallbacks` takes a finished run and makes the proposals of its
[selector drift](07-healing.md#selector-drift-as-an-early-warning): each is a heal session that starts and ends
`proposed`, with no agent, device or flow run, and the caller calls it after a run as it does `heal_requests`.

After a session, `heals` lists a project's, `heal` reads one with its proposal, and `accept_heal` and `reject_heal`
decide about it. They need no agents. `auto_apply_heal` is `accept_heal` without a person, recorded `autoApplied`:
only for a run whose mode was `auto`, and a proposal `healing.autoApply` allows and nothing superseded. `events` and `evidence` find a past heal session in the index, and one whose
process died reads as abandoned (ADR-0016). `accept_heal` writes every flow file the proposal repairs or none: when
one can't be written, or the decision can't be recorded, the earlier ones are put back and the proposal stays
pending. A lock in the store (`heals.lock`) is held over the superseded check, the writes and the decision, so of two
processes deciding at once, one is told to try again.

**Device frames (D62).** `Engine::screen_frames` is how the app follows a session's device: a stream of
`DeviceFrame`s (JPEG, pixel size, capture time), the session's `ScreenFrames`
([05 §1.3](device-layer/interfaces.md#13-screen-frames)) behind a lookup. It throws `INVALID_ARGS` for a session this
engine didn't start and for a `rate` or `scale` out of range. It runs only while it is read: nothing is captured
before, and dropping it stops it. Reading before the driver is up (`building`,
`preparingDevice`) waits for it; the stream ends, without an error, once the session has ended and its driver
stopped, or at once for a session that ended without a device. A frame that fails is skipped. A driver a run starts
again is followed; one that vanishes and isn't replaced in 30 s ends the stream with `DRIVER_UNAVAILABLE`. Frames bypass the event log:
they are not events. What a session records of its screen is §3.1.

### 3.1 The frame track

A run session records its device's screen from the moment its driver is up until the driver stops, so that a
finished, failed or cancelled run can be replayed (D62, D81). A run started with recording off (`crampet run
--no-recording`, the app's Recording switch) writes no frame track and asks the driver for no frames, unless a live
mirror is open; its evidence is the same and its replay falls back to the snapshots:

```
artifacts/run~frames/<n>.jpg          # the pictures, numbered from 1
artifacts/run~frames/index.ndjson     # one line per frame
{"at":"2026-12-13T09:12:00.250Z","file":"run~frames/7.jpg","width":398,"height":865,"seq":8}
```

- No flow id can be `run~frames` (nor hold a `~`), so a flow's evidence never lands in it (D30, as D71's folder).
- `at` is when the picture was captured, to the millisecond (an entry's `at` is only to the second), by the device's
  clock, which on a simulator is the event log's. `file` is a path in `artifacts/`, `width` and `height` the
  picture's pixels.
- A line is written when the screen has changed, and for every `runStepStarted` and `runStepResult`, with `seq`
  naming that entry. A picture seen a moment before is named again rather than written again.
- A `runStepStarted` line names a picture from before the step acts: the newest one the recording already had when
  the entry was logged, or, for a run recorded step by step, the one of the last `runStepResult` if that is newer, as
  it may still have been on its way then. The run never waits for a capture. Only when there is no picture yet is one
  captured for it.
- A `runStepResult` line names a picture captured after the result was logged.
- The picture of a step's start or end is the line with its `seq`; the one at any other moment `t` is the line with
  the latest `at` that isn't after `t`. Lines aren't always written in `at` order.
- Pictures are 0.33 of the screen's pixels. A recording captures for each `runStepResult`, when it stops, and at its
  own pace (`Recording`): about four a second, so a change shorter than that may be missed; or, for `crampet run
  --ci`, only when 5 seconds pass without a picture, so what changes and changes back between two steps is missed (a
  capture costs about 125 ms of CPU on the simulator, #358). While a live mirror is open it takes the mirror's newest
  picture instead of capturing its own, which costs no capture; sizes follow the mirror's scale then.
- Pictures aren't redacted, like screenshots (D26). They are never sent to an agent (boundary 7).
- Frames are written as they come, so a session that is cancelled or whose process dies keeps them; a reader skips a
  torn last line. A track that can't be written, or a step mark left without a picture when the recording stops, is
  a warning in the log and leaves the run's result alone.
- `Engine::evidence` doesn't list the track, and no event announces it: `Engine::frame_track` reads it, for replay
  (`recorded_frame_track` and `recorded_evidence` read a folder Engine needn't know, as `recorded_events` does).
- Authoring sessions don't record one: their screens follow D71, which keeps no picture while a secret is shown.

The index's rows for a run can be rebuilt from these alone: `runStarted` and the terminal `stateChanged` give the
`runs` row, `runStepResult` and `runFlowFinished` a result with its steps, and `runStarted`'s texts the version of
every flow that ran. `RunProgress` folds them, `runSelected` included, into a verdict per flow (finished, stopped
midway, skipped, not run) that the CLI's summary and JUnit render, so either can be rebuilt for a past session too.
A retried flow has one verdict, its latest attempt's; when a cancel or an `error` cuts a retry short, the failure
before it stands.
A log older than `runSelected` folds as if it selected the flows that started. Authoring and heal sessions' events are
above.

## 4. CLI (`crampet`)

`crampet --help`, and each command's `--help`, list the commands and their options (`crates/cli/src/spec.rs`, whose
text `contracts/baseline/cli` pins). Each calls `Engine`; what follows is what they promise that their help can't say.

`CRAMPET_LOG=<level>` (`off`, `error`, `warn`, `info`, `debug`, `trace`) also writes the engine's log to stderr: a
failed session, and the error a command fails with, with where it was made and its causes (`{error:#}`,
`crates/cli/src/logging.rs`). Unset, nothing is logged, so the output stays the baseline's. Session failures are
redacted of the session's secrets; a cause from below (an I/O error, a child process) is printed as it is.

`device` (#188) is for building and debugging what an agent sees: it calls the device tools by hand against a live
simulator. It prepares the device as a run does (`Engine::open_device`, which prepares the device as `start_run` does:
build the app and the driver while the pinned simulator boots, then install and start the driver side by side), launches the app with the
`--launch-arg`s, and then prompts. A line is a tool and its arguments, `tap {"ref":"e3"}` or `tap ref=e3`
(`name=value` pairs; a JSON number, boolean or null stays one, anything else is a string); `tools` lists the tools,
`help <tool>` shows a description and schema, `quit` or end of input ends. The result is printed as the agent would see
it, because the call goes through the same tools (`DeviceTools`): refusals print as `error: …` on stderr
(the session goes on), and `fill_secret` resolves in the tool layer, so a secret is typed but never printed
(boundary 7; `--env` names where secrets come from). `screenshot` writes the JPEG into the session's folder under
the store and prints its path. Piped input works, one call per line.
*Why a prompt, not a session with one command per call:* refs (`e3`) live in the in-process `DeviceSession` and are
checked against the latest screen it showed, so separate invocations would need a daemon and IPC to keep them
valid. A prompt keeps them in the process that owns the device, needs nothing else, and stops the driver when it ends.
`crampet mcp` (#60) reuses `DeviceWorkbench`'s tools (a tool's call is the same one an MCP request
makes). Ctrl-C stops the driver and exits 130; the simulator stays booted, as after a run. Exit codes: `0` quit,
`2` the session couldn't start.

`author` (#35) runs an authoring session in the project `--project` is in: `start_authoring` with the intent and the
options (each one of `AuthoringRequest`'s; `--model` sets every authoring role, or one as `role=model`), then the
session's events as `events` streams them, with a prompt at each state that waits: the plan's open questions one by
one (sent back as an edit of the whole plan), then its approval or what to change; the Operator's question, where `y`
allows a refused dangerous label once; the recording's approval or what to do differently; each verification run's result
(`Run 2 of 3 passed`, and `Golden:` once the last passes), the draft's YAML, and whether to save. `q`, a `no` to saving or the end of input cancels the session. A reply the session
refuses is printed and asked again. Piped input works, one reply per line. Ctrl-C cancels the session, which stops
its driver, and exits 130. Exit codes: `0` the flow was saved, `1` the session failed or ended without saving, `2` it
couldn't start.
*Why a prompt in one process:* the session lives in the engine that started it, and `reply` reaches only that
engine's sessions, so the human's side runs where the session does, as `device`'s does.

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

`doctor --clean` first deletes every simulator runs created when a model and OS had none (D66: those named exactly
`Crampet <model> (iOS <version>)`, or `(iOS <version>, fewer services)` (D84), whichever project's run made them), then checks as usual. `doctor` checks, in this order: the selected Xcode (27 or later), the available iOS simulators and their runtimes,
where CrampetDriver is and why there (`DriverSources::locate`, D55: `CRAMPET_DRIVER_SOURCES`, next to the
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
stays in the adapter that owns each tool (`device-ios`: `Xcode`, `SimctlLifecycle`, `DriverBuild`; `agents`:
`ClaudeCodeCli`'s version and sign-in checks); `Engine` only decides what passes and what to say.

`inspect` and `init` look at the folder `path` (by default the current directory) itself, the app's repository root.
`inspect` prints the kind of project, the apps its schemes build (scheme, container, bundle id, configuration) and
what the inspector saw; a kind Crampet can't test is reported with the reason and exits `0`. `init` refuses a folder
that's already a project before asking `xcodebuild` anything, inspects it while listing the simulators, then writes
`.crampet/crampet.yaml` with a new `project.id` (D36), the app and the device, creates `.crampet/flows/` and a
`.crampet/.gitignore` that ignores `local/` and `env/*.env`. It picks the only app, or the one `--scheme` and
`--bundle-id` narrow it to; several or none left is `INVALID_ARGS`, listing the apps. The device is pinned with its
OS's major version (D49, D66: `os: "27"`): the `--device` model (a simulator's model, not its name), by default the newest iPhone (on the newest iOS an iPhone simulator has, the
latest generation's base model: `iPhone 18` before `iPhone 18 Pro`), on the newest iOS it's available with
(`newest` in `device-ios`). An unsupported project, a folder that's already a project, or no
matching simulator exits `2`.

`services` shows and changes which of iOS's services the project's simulator goes without (D84), in `crampet.yaml`,
which is rewritten in canonical form without its comments (O4). Each subcommand that changes something prints the list
as it is now. In the fast mode, `on` and `off` change what it keeps. A run without some prints them under the device's
line, and its JUnit report has them as the `servicesOff` property.

`build` builds the target `crampet.yaml` names for `--platform` in the project `--project` is in (found as `env`
finds it) through `BuildStrategy`, as a run does: Xcode's incremental build, in a DerivedData kept per checkout, so
a build with nothing to do takes about a second (D47); `--force` builds from clean. It prints the copy of the `.app`
the build handed out (D48), the build's fingerprint (a hash of the app: it changes only when the app does) and how
long it took. Xcode doesn't report whether it rebuilt anything, so neither does `build`: an unchanged fingerprint
says the app is the same. A failed build exits `2`, with the build log's path in the hint.

`run` runs the flows of the project `--project` is in (found as `env` finds it); each option is one of
`RunRequest`'s (D51), so the CLI only parses them, calls `start_run`, and prints the session's events as `events`
streams them. It selects the flows with one of the `--flow` ids or one of the `--tag`s (all flows without either);
an unknown id or tag is an error ([04 The project's flows](04-flow-format.md#the-projects-flows)).
`--env` names an environment `crampet.yaml` declares; without it the run has none. Flows that can't run in the
environment are skipped, or, named with `--flow`, an error. `${vars.…}` come from `--var`, then the env var, then
`.crampet/env/<name>.env`, and every one the selected flows use must have a value before the run starts (D40, D41;
[04 Environments](04-flow-format.md#environments-d40-d41)); a later `--var` for the same name wins. These errors exit
with `2`, before anything is built. `--locale` sets the simulator's language and region for this run (D29),
`--device-id` runs on that simulator instead of the model `crampet.yaml` pins (D54); without it, a run with no
simulator of that model and OS creates one (D66), `--ci` records the run's trigger
as `ci`, and `--artifacts-dir` puts the session's folder (`events.ndjson`, `artifacts/`, the frame track of §3.1 in it) in `<dir>/<sessionId>/`
instead of the store. `--no-recording` doesn't record the screen (§3.1): less CPU on the device runner, but no frame
track to replay. A `--ci` run records one picture per step (§3.1), and any other a few a second. `--watch` runs the flows, waits, and runs them again when a flow file or
`crampet.yaml` changes (`ProjectWatch`; a change made during a run counts) or on Enter, until Ctrl-C. Each is a run session of its own, and they
share one driver ([ADR-0019](adr/0019-keep-the-driver-between-runs.md)), and another
Crampet that needs the simulator in between gets it: the next run then starts a new one. A flow
that doesn't read or an app that doesn't build is reported, and the next change or Enter tries again. Ctrl-C exits
130 when it stops a run, 0 while waiting. With `--ci` or `--junit` it's a usage error. A watched run heals only with
`--heal`: a heal on every save would spend an agent on a half-written flow.

After the run (and after `--junit` is written), `run` heals what `automatic_heal_requests` gives, one after another,
printing each one's outcome, cost and next command, then proposes the fallbacks the run passed through
(`promote_fallbacks`), then applies what `auto` allows ([07 Heal policy](07-healing.md#heal-policy-crampetyaml--healing)).
The mode is `--heal`, else `crampet.yaml`'s (Q5); `--heal off` calls no agent and needs no API key (boundary 4).
Neither a heal nor a promotion that fails changes the run's results or exit code. When no agent can be used (no
`claude`, no sign-in), the rest of the heals are skipped, saying how to turn healing on. Ctrl-C stops the heal at
work and starts no other; nothing is then applied, and the exit code stays the run's.

`heal <run-id>` heals a finished run later, whatever its mode: it takes the `--var`s again, as the run doesn't keep
them, and applies proposals when the run's mode was `auto`. A run that doesn't exist, or has no failed flow, is an
error (`2`). It exits `0` when every failure got a proposal or needs no repair (flaky, resolved), `1` when one
didn't, `2` when a heal couldn't start or had no agent, `3` when every repair was applied and every failed flow was
seen passing with one (as for `run`, [07](07-healing.md#heal-policy-crampetyaml--healing)), `130` on Ctrl-C. A repair
of a cause that also failed other flows says they weren't run with it.
`proposals` (`list`, `show`, `accept`, `reject`) calls `heals`, `heal`, `accept_heal` and `reject_heal`; a proposal
is named by its whole id.

It prints a line as the session builds and prepares the simulator, the device, OS, locale and app fingerprint once
the run has started, then each flow's steps as they finish (status, path, intent, duration, then warnings or the
error) and how the flow ended; of the log's lines, only warnings and errors. The summary gives the counts (passed, failed, errored, flaky, stopped, skipped, not run), each flow that
didn't pass with the step it stopped at, its error and the full paths of the evidence where it stopped
(`divergence.png`, `divergence.snapshot.json`, `crash.ips`, D30, told apart by `EvidenceFile.Kind`) and its folder
of step snapshots, the flow a cancel or an error stopped midway and its step, the skipped flows with why
(from `runSelected`), the flows a cancelled or failed run didn't get to, and the session's folder. A session that
ended `error` (a build, the simulator, the driver) also prints its error and hint on stderr, and so does a log that
couldn't be read to its end, after the summary of what was read. Output is line-buffered, so a CI log shows each
line as it's printed. Ctrl-C cancels the run through `Engine::cancel`, which stops the driver (with its shutdown
request) and everything it started and logs `cancelled`; the summary still prints.

`run`'s exit code is its `RunOutcome` (Engine, from the session's state and flow results, so the app shows the
same verdict): `130` cancelled (as a shell reports an interrupt); else `1` a flow failed; else `2` the run couldn't
start, ended `error` or didn't end, or a flow couldn't go on (a flow result's `error` status: the device or the driver);
else `0`. A failure wins over an error, so a driver crash after a failed flow doesn't hide the failure. Skipped
flows don't count, and a flaky one counts as passed (D85).

`--junit <path>` also writes the run as JUnit XML (#19) once the session ends, whether it completed, was cancelled
or ended `error`; not when the run couldn't start. It renders the same verdicts as the summary (Engine's
`JunitReport`, whose doc comments describe the file), one testcase per flow selected or skipped. Flows the run didn't get to are
`skipped` when it was cancelled and `error`s otherwise, so a failed build doesn't read as green in CI. A report that
can't be written turns a run that passed into exit `2`; any other exit code stays. A flaky flow's testcase passes and
holds its failed attempts as `flakyFailure`, as Maven Surefire does.

After `run` (not with `--ci` or `--watch`) and `device`, the driver keeps running in a background process, so the next
one starts in about half the time ([ADR-0020](adr/0020-a-background-service-for-the-driver.md)). The command that
starts that process says so on stderr. `background` says whether it's on, whether it's running, and which simulators
are ready; `background off` and `on` change the machine's setting, the same as the app's "Keep the simulator ready
between runs"; `background stop` ends the process once a run in progress is over. It ends by itself after 10 minutes without a command.
Its log is `background/service.log` in the store. `background serve` is the process itself.

Ctrl-C stops any command: the first one cancels it, so it stops its child processes in
order (`ProcessRunner` starts each in a process group of its own, which a terminal's SIGINT doesn't reach), and
exits `130`. A second Ctrl-C quits at once, leaving what's still running.

Exit codes: `0` ok, `1` test failures, `2` environment/config error, `3` passed after auto-heal, changes pending
(`run` and `heal`, [07](07-healing.md#heal-policy-crampetyaml--healing)), `130` stopped by Ctrl-C.
