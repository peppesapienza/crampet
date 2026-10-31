# 09 — macOS app

> **Map** (read a section, not the file)
> - Principles · Project settings · Structure (the `CrampetUI` package) · Scenes & navigation · State & the Engine
>   seam · Design system · Screens (v1) · Seeing the device · Previews & tests · SwiftUI notes for macOS 27 ·
>   Distribution

## Principles
- A thin SwiftUI front-end over the `Engine` actor (module `CrampetEngine`), linked in-process. If logic would be needed in CI, it belongs in `packages/core`.
- Every screen is a projection of engine events. The app can quit and reopen a session from its event log.
- Swift 6 language mode, strict concurrency, `@Observable`, default MainActor isolation (app target only), SwiftUI only.
- Dark, quiet and keyboard-first: native chrome, flat content surfaces, one accent, status that reads at a glance
  (D56–D58). Every action in a menu is also in the ⌘K palette.

## Project settings (applied 2026-09-27)
| Setting | Now | Target | Why |
|---|---|---|---|
| `ENABLE_APP_SANDBOX` | ✅ NO | — | Must spawn `xcodebuild`, `xcrun simctl` and `claude`, and read arbitrary project folders. [ADR-0006](adr/0006-no-app-sandbox.md) |
| `SWIFT_VERSION` | ✅ 6.0 | — | Strict concurrency |
| `ENABLE_HARDENED_RUNTIME` | ✅ YES | — | Notarisation |
| `MACOSX_DEPLOYMENT_TARGET` | 27.0 | 27.0 (decision Q11) | |
| Location | ✅ `apps/macos/CrampetMac.xcodeproj` | — | Target and scheme `CrampetMac`, product `Crampet.app`. Links `CrampetFeatures` from `packages/ui` and `CrampetEngine` + `CrampetPrimitives` from `packages/core` (ADR-0015) |

## Structure
The app's UI lives in a local package, `packages/ui` ([ADR-0014](adr/0014-macos-ui-package.md), D59), and the app
project in `apps/macos` ([ADR-0015](adr/0015-packages-and-apps-layout.md)):

```
apps/macos/
  CrampetMac.xcodeproj            target and scheme CrampetMac, product Crampet.app: links CrampetFeatures and core
  CrampetMac/                     composition root only: CrampetApp.swift (Engine, scenes, commands), assets, entitlements
packages/ui/
  Package.swift                 package CrampetUI · macOS 27 · Swift 6
  Sources/
    DesignSystem/               CrampetDesignSystem: Tokens/, Styles/, Components/, Gallery/ (SwiftUI only)
    Workspace/                  CrampetWorkspace (no views): Window/ (the window model, Route, Appearance,
                                ProjectOpening), Sessions/ (SessionEvents, SessionReplay, RecordedSessionModel),
                                Runs/ (RunViewState, RunModel, RunSetupModel, RunLauncher), Device/ (the live mirror's model); Engine's conformances sit next to their protocols
    Features/                   CrampetFeatures: Window/ (the project window: sidebar, toolbar, inspector, commands)
                                Welcome/ Overview/ Flows/ Runs/ Heal/ Environments/ Settings/ Sessions/;
                                Author/ and Palette/ come with their screens
  Tests/
    WorkspaceTests/             reducers over recorded events.ndjson (Swift Testing)
  Fixtures/sessions/            recorded session folders for previews and tests (D61)
```
The root `Crampet.xcworkspace` opens this project with `packages/core`, `packages/ui`, the CLI, the driver and the
sample app in one window (#154).

Features → Workspace and DesignSystem → `packages/core`. DesignSystem never imports `Engine` or a domain module;
only the composition root and Workspace's conformances name `Engine`.

## Scenes & navigation
- **`WindowGroup(for:)` keyed by a checkout's folder: one window per checkout** (D60). A `Project` is a checkout
  (D45), so two worktrees of one project can be open side by side, each with its own sessions, selection and
  inspector. macOS restores them on relaunch.
- **Switching checkouts:** the project switcher at the top of the sidebar, and ⌘K, list the project's checkouts
  (`Engine.checkouts`, #132), then recent projects. Choosing one focuses or opens its window; ⌥ replaces the current
  window's checkout through the window's value binding. Window → Merge All Windows gives one tabbed window.
- **`Window("Welcome")`**: recent projects, Open…, Init, a doctor summary. It opens when no project window is open.
- **`Settings`**: appearance (Light / Dark / System, dark by default: D57, applied as `NSApp.appearance`, since
  `.preferredColorScheme(nil)` doesn't put back a window it forced), later the default device and budgets. How agents
  sign in moved to each window's Agents screen (#197), next to the roles that use them.
- **Agents** (under Settings in every project window's sidebar, each agent program a row below it, #197, [ADR-0017](adr/0017-own-claude-login-by-default.md)): the
  agent programs (Claude Code; Codex with #198) and, per role, its agent and model, saved to `crampet.yaml`
  (`Engine.setAgent`, shared with the team and CI). Claude Code's page shows the sign-in order (agent variables, the
  Keychain's API key, the Claude account with its email and plan, the one in use marked), the login's directory
  (`~/.claude` by default, or another with a login of its own), the terminal command, the `claude` path, a test
  request, and the agent variables (the login shell's read-only, the ones set here, secrets in the Keychain, presets
  for Bedrock, Vertex and a base URL). `AgentSignInModel` (Workspace) drives it through `AgentAccess`, the roles go
  through `AgentConfiguring` on `ProjectWindowModel`; `Engine` conforms to both.
- **Commands:** Run ⌘R, Run again ⇧⌘R, New flow ⌘N, Command palette ⌘K, Inspector ⌥⌘I, Cancel session ⌘. ; the
  palette lists the same commands plus flows and checkouts. Later: a `MenuBarExtra` with live runs and proposals.
- **In a window:** a two-column `NavigationSplitView`. The sidebar lists the project's places (Overview, Flows, Runs,
  Heal inbox, Environments), then a Settings section (Agents, and each agent program with a dot once it can sign in),
  above its live sessions, each with a status dot (as Conductor lists workspaces). The
  detail has its own `NavigationStack` (Flows → flow → step). The `.inspector` holds context: the live device, a
  step's evidence, a session's cost. The selection is a `Route` on the window's model, restored with
  `@SceneStorage`.
- **Toolbar** (unified, the system's, flat over the columns: D56): breadcrumbs in place of the title, the
  environment and device pickers, New flow, Run, the inspector toggle. `visibilityPriority` decides what overflows
  first.

## State & the Engine seam
Each session's model follows `engine.events(session)` from a view's `.task`, so leaving the screen cancels the
subscription (the session goes on in Engine). It folds each entry into a value-type view state with a pure reducer.
A run's fold is Engine's `RunProgress`, which `crampet run` prints from too, so the app and the CLI can't tell one
log differently; the view state wraps it and adds what only the app needs:

```swift
@dynamicMemberLookup struct RunViewState: Equatable {
  private(set) var progress = RunProgress()   // state, flows with their steps and evidence, log, outcome
  var phase: SessionState { progress.state ?? .queued }
  mutating func apply(_ entry: SessionEntry) { progress.apply(entry) }   // pure; tested over recorded logs
}

@MainActor @Observable final class RunModel {
  private(set) var state = RunViewState()
  private let sessions: any SessionEvents
  func follow(_ id: SessionID) async {       // resumes after state.lastSeq; keeps a stream error in `failure`
    for try await entry in await sessions.events(id, from: state.lastSeq + 1) { state.apply(entry) }
  }
}
```
- Workspace declares narrow protocols per feature (`FlowCatalog`, `RunLauncher`, `SessionEvents`, `Doctoring`, …).
  `Engine` conforms in one file; its method names already match. The models take them as `some P`, stored as `any P`.
  App-0 (#39) has `SessionEvents` (`events(_:from:)`) and `ProjectOpening` (`openProject`).
- A window's value is a `CheckoutReference` (the checkout's folder); `OpenCheckouts` tracks the open ones so the
  Welcome window opens again when the last closes.
- The sidebar's Sessions section is `SessionListModel` over `Engine.sessions(of:limit:)` (`SessionListing`), read when
  the project opens and whenever the selection moves, as runs also start from the CLI. A session row is a
  `Route.session(id)`; its screen follows `engine.events(id)` into a `RunModel`, which serves past and live sessions
  alike. `SessionReplay` is keyed by session id, as Engine is, and fails an unknown one with `INVALID_ARGS`.
- Debug ▸ Open Session Log… (debug builds) still opens any session folder in a Recorded Session window, for a log
  Engine doesn't list (a copied one, or one run with `--artifacts-dir`): `RecordedSessionModel` replays its
  `events.ndjson` through `SessionReplay` into `RunViewState`, via `Engine.recordedEvents(inSession:from:)`, so the
  app never imports Persistence.
- Welcome opens again when the last project window closes: a window's close (`NSWindow.willCloseNotification`),
  not its content's `onDisappear`, which also fires when a window tab is hidden. A project window asked for without
  a checkout (the tab bar's +) opens Welcome and closes.
- `@State var model = RunModel(…)` is safe on macOS 27: `@State` is a macro there and creates an `@Observable`
  model once per view lifetime.
- The Flows screen (#42): `FlowCatalog` (Engine's `allFlows`, `lastResults`, `checkFlow`, `saveFlow`) feeds
  `FlowsModel` (rows with tags, worst selector grade and last result; filters) and one `FlowEditor` per opened flow,
  which checks the YAML as it's typed and saves it in canonical form (no comments kept, O4). A flow's id can't be
  edited there. The window model keeps the `FlowsModel`, so drafts survive a visit to another place.
- Engine use cases the app needs that don't exist yet: `startAuthoring`, `reply`, `proposals` / `accept` / `reject`
  ([08 §3](08-interfaces.md#3-engine-public-api-swift-sketch)).

## Design system
`CrampetDesignSystem` holds every value a view uses; no view writes a literal color, size or radius.
- **Color**: slightly cool neutrals with hairline borders instead of shadows, a near-white primary button, one accent
  (glacier teal: focus, links, agent activity), and a separate semantic set. Each token is an asset-catalog color
  with dark and light values (D57), exposed as `ShapeStyle` members (`.background(.surface)`,
  `.foregroundStyle(.inkMuted)`).

  | Token | Dark | Use |
  |---|---|---|
  | `canvas` | `#0B0B0D` | window content |
  | `sidebar` | `#0F0F12` | the sidebar, inspector, side panels |
  | `surface` | `#131317` | panels, tables |
  | `raised` | `#1A1A1F` | selected rows, inputs |
  | `hairline` / `hairlineStrong` | `#24242B` / `#33333C` | borders |
  | `ink` / `inkMuted` / `inkSubtle` | `#EDEDF1` / `#A0A0AB` / `#6C6C78` | text: primary, secondary, labels |
  | `glacier` | `#5FD4C6` | accent |
  | `pass` / `fail` / `running` / `attention` | `#4CC87F` / `#F26D6D` / `#6EA8FF` / `#F2B84B` | passed, failed or destructive, executing, needs input |
  | `syntaxKey` / `syntaxString` / `syntaxValue` | `#8FB8FF` / `#B8E0A0` / `#E8B6FF` | YAML keys, quoted strings, plain values (`YAMLSyntax`; comments use `inkSubtle`) |

  Each has a designed light value in the asset catalog (`Sources/DesignSystem/Resources/Colors.xcassets`), checked in
  both themes in the gallery.
- **Type** (D58): SF Pro and SF Mono through `Font.TextStyle` (body 13, callout 12, caption 11, headline 13
  semibold, title2 17, largeTitle 26 on macOS); ids, selectors, YAML and logs use `Font.code` (callout,
  `.monospaced`).
- **Space and shape:** a 4 pt grid (`Space.xxs` 2 … `Space.xxl` 32); `Radius.badge` 4, `.control` 6, `.group` 8,
  `.panel` 10, `.sheet` 12, and capsules; `Stroke.hairline` borders. Shadows only on floating layers (palette, toasts,
  popovers).
- **Styles:** `.buttonStyle(.crampet(.primary | .secondary | .ghost | .destructive | .agent))`,
  `.textFieldStyle(.crampet)`, tabs, `KeyHint("⌘R")`, `StatusBadge("Executing", tone: .running)`, `StatusDot(tone)`,
  `SelectorGradeBadge(grade)`. DesignSystem can't see the domain, so badges take its own `StatusTone` and
  `SelectorGrade`; Features maps session, run and step states to them (`RunViewState+Presentation`), a run's
  verdict through `RunViewState.outcome`, which is Engine's `RunOutcome`, so the app and `crampet run` agree.
  `Panel` is the flat content panel (surface, hairline, `Radius.panel`).
- **Domain components:** `SessionRow`, `StateStepper` (a session's state machine as a rail), `StepRow`, `CodeView`
  (read-only highlighted YAML in one `TextEditor`, so selection spans lines), `FlowDiffView` (`FlowDiff`),
  `DeviceFrame` (a frame or screenshot in the shape of the glass; the target element's outline comes with the screens that need it), `DeviceMirror` (the live device), `SnapshotWireframe` (a snapshot's frames, plain rects, the matched one filled and the nearest dashed), `ReplayTimeline`, `ToolCallRow`,
  `QuestionCard`, `Composer`, `CommandPalette`.

## Screens (v1)
1. **Welcome and projects** (#40). The Welcome window is this screen: `Engine.recentProjects()` (the index's projects whose
   folder still holds `.crampet`), Open…, Set Up Project… (a sheet: `inspect` shows the detection, the user picks the app,
   `initProject` writes `.crampet/` and opens the window) and the doctor panel (`doctor().checks()`, run when Welcome opens; its checks show as they finish,
   with each failure's hint: install Claude Code, sign in to Claude or set an API key, the Xcode version). The detection
   shows the kind, the evidence, and the schemes with their bundle ids.
2. **Overview.** The project's flows, recent pass rate, selector debt and pending proposals; what needs attention
   (an agent's question, a proposal, weak selectors); recent runs.
3. **Author.** A thread, as in Conductor:
   - intent and environment → an editable plan checklist (reorderable) → approve;
   - live: the agent's narration and tool calls with a thumbnail each, the session's state as a rail, questions
     inline with quick replies and a composer; the live mirror in the inspector;
   - review: the recording replayed (see below) → Approve / Reject with feedback;
   - synthesis diff → verification progress → Save.
4. **Flows.** A table (tags, steps, worst selector grade, last result, duration); a flow's Steps (intent, action,
   selector, grade, lock), YAML and History; Maestro export.
5. **Runs** (#43). The table lists every session of the project, newest first (`SessionListModel`): started, what
   ran, result, flows passed, duration. Run in the toolbar (⌘R) runs every flow in the environment and on the
   device its two pickers hold (`RunSetupModel`: the environments `crampet.yaml` declares, the simulators from
   `Engine.simulators()`, by default the model it pins); New Run picks flows by hand or by tag. Both go through
   `RunLauncher`, which `Engine` conforms to, and open the new session, whose page is the live progress: state
   rail, flows, the chosen flow's steps, the evidence files and the log. Its header carries the run's time, counting
   while the session has no end, and Cancel (⌘.), offered only for the runs this window started: only the `Engine`
   that started a session can stop it. The sidebar and the table list again whenever the session on screen changes
   phase, as the one read after launching runs before the session is indexed. Heal stays off until healing exists.
   Not built: JUnit export (the engine has none until M5), replay of a finished run (#136), a progress bar (a run's
   flow count isn't in its log) and telling a run whose process died from a live one (#186).
   - **Evidence** (#193): a `Run | Evidence` tab picker under a session's header (`ProjectWindowModel.sessionTab`,
     kept from one session to the next). `EvidenceModel` (Workspace), behind `EvidenceReading`, which `Engine`
     conforms to, reads the session's files (`Engine.evidence(of:)`) whenever another flow finishes, as a flow's
     files are written then. Each file's flow and step come from its D30 name (`EvidenceFile.Name`, Execution),
     its intent from the log.
   - The tab opens with "Where it stopped" for each flow that didn't pass: the screenshot, the step and its error,
     the elements nearest to what it looked for (`SelectorMatcher.nearest`, which also searches system surfaces,
     as alerts are), and the last run that passed the flow (`lastGreenEvidence`). Compare shows the two snapshots
     side by side with the elements one has and the other doesn't.
   - Then every file grouped by flow in run order, passed flows folded; filters by kind and a search over flow,
     step, intent and path. ↑↓ move, Space opens Quick Look, double-click opens, the context menu adds Show in
     Finder and Copy Path. The inspector previews the chosen file: a snapshot as a `SnapshotWireframe` (its
     match, or the nearest elements, marked) and its tree, a screenshot, a log's last 200 lines.
   - The nearest elements are the app's only: the runner's `TARGET_NOT_FOUND` message doesn't list them yet. The
     Debug menu's Recorded Session window keeps the plain list of paths.
6. **Heal inbox.** Triage class, confidence and rationale; the patch as a YAML diff with its invariant checks;
   before and after; verification runs; cost → Accept / Reject.
7. **Settings.** As listed under Scenes.

## Seeing the device
- **Live mirror** (D62): the inspector, and a larger focus view, show the device live during runs and authoring,
  from frames CrampetDriver streams on its loopback API. View-only in v1. No Screen Recording permission, and
  Simulator.app needn't be open. The driver captures off the main thread at ~7–8 fps (spike #134: a capture is
  ~100 ms whatever the size); the inspector uses 0.33×, the focus view 0.5×, and frames flow only while a mirror is
  visible. Driver command #141, `ScreenFrames` port #142, mirror view #143.
- **The mirror in the app:** `DeviceMirror` (DesignSystem) draws the newest JPEG in a `DeviceFrame` under a LIVE badge
  (the frame rate in its tooltip), or a still "Waiting for device" screen before the first frame; it takes plain
  values. `DeviceMirrorModel` (Workspace) follows `DeviceStreaming`, which `Engine` conforms to through
  `screenFrames(of:scale:)`, and measures the rate from the frames' capture times. `LiveDeviceMirror` runs it from a
  `.task`, so hiding the inspector or leaving the session cancels the stream. The inspector's Device section, on a
  session's route, asks for 0.33×; its Enlarge button opens a sheet at 0.5× (a sheet, not a window, per the notes
  below) and pauses the inspector's own stream meanwhile, so one capture serves the device. A session the sidebar lists
  as ended doesn't stream. `Engine` only streams sessions it started: for another process's run (`crampet run`) the
  mirror says "No live device".
- **Replay:** every session records video (`artifacts/video.mp4`, #135), with its start time logged so any event's
  `at` maps to a video offset. The app replays a finished session like product session replay (Amplitude,
  FullStory): the video beside the session's events, with steps, flows and failures as markers on the scrubber;
  choosing an event seeks the video; ←/→ step through events (#136). Step thumbnails come from the video
  (`AVAssetImageGenerator`), so runs don't pay for extra device screenshots (D26).

## Previews & tests
- Previews and app tests run against **recorded event logs** (D61): replay services in Workspace stream session
  folders from `packages/ui/Fixtures/sessions/` (copied from E2E runs) through `SessionEvents`, timed or all at
  once (`SessionReplay`, `.recorded(maxGap:)` or `.immediate`). Calls that return one answer (`flows`, `flow`,
  `doctor`, `checkouts`) get small fakes.
- The fixtures: `fixture-flows` (the fixture app's six flows, all passed; its `frames/` are eight JPEGs the driver
  served at 0.33× during a run, which `FrameReplay` serves as `DeviceStreaming`), `cancelled-run` and `boot-timeout` (a
  session that ends in `error` before its run starts). `fixture-flows` is copied from an E2E run of 2026-10-17;
  recording it again is #151.
- `swift test --package-path packages/ui` runs the reducers. Authoring and heal logs are hand-written until those
  sessions exist; record them again when `SessionEvent` changes (D46).
- The design system's gallery previews every component in both themes.

## SwiftUI notes for macOS 27
- Used: `@State` as a macro (lazy `@Observable` models), `reorderable()` (plan review), `visibilityPriority` (toolbar
  overflow), item-bound `alert` / `confirmationDialog`, `\.backgroundProminence` for selection in custom rows,
  `Table`, `.inspector`, `@SceneStorage`, `WindowGroup(for:)`.
- Reported problems to design around (check before relying on them): a view that presents a **popover** more than
  once can crash, and `reorderable()` crashes with `if #available` or a popover inside: prefer sheets and the
  inspector. Text selection can't span several `Text` views: long text goes in one read-only `TextEditor`. The app
  menu is built once: state-dependent actions belong in the toolbar and the palette.

## Distribution (open source, MIT)
- GitHub releases: a Developer ID-signed, notarised `.app` (zip/dmg).
- Homebrew cask for the app and a formula for the CLI.
- Sparkle for updates (later).
- The built iOS driver (the `.xctestrun` and its products) ships inside the app bundle
  (`Contents/Resources/driver/`), built by the release pipeline with the Xcode the release supports, so there is no
  build on first use (D55, amended 2026-10-19; #138). `doctor` compares the Xcode the products were built with against
  the selected one and warns on a mismatch. The app carries its own `crampet` (`Contents/Helpers/`) with an "Install command-line tool" item
  that symlinks it; the cask can expose the same binary. The layout packages follow is in
  [05 Where the driver is](device-layer/ios.md#where-the-driver-is).
