# 09 — macOS app

> **Map** (read a section, not the file)
> - Principles · Project settings · Structure (the `CrampetUI` package) · Scenes & navigation · State & the Engine
>   seam · Design system · Screens (v1) · Seeing the device · Previews & tests · SwiftUI notes for macOS 27 ·
>   Distribution

> **Rebuild under way**: the app is being rebuilt with [GPUI](https://gpui.rs) ([ADR-0018](adr/0018-rust-rebuild-with-gpui.md)).
> The principles and screens below carry over; what changes (previews, chrome, type, video, packaging) is in
> [13-rust-rebuild §6](13-rust-rebuild.md#6-the-gpui-app). The SwiftUI specifics describe the current app.

## Principles
- A thin SwiftUI front-end over the `Engine` actor (module `CrampetEngine`), linked in-process. If logic would be needed in CI, it belongs in `packages/core`.
- Every screen is a projection of engine events. The app can quit and reopen a session from its event log.
- Swift 6 language mode, strict concurrency, `@Observable`, default MainActor isolation (app target only), SwiftUI only.
- Dark, quiet and keyboard-first: native chrome, flat content surfaces, one accent, status that reads at a glance
  (D56–D58). Every action in a menu is also in the ⌘K palette.

## Project settings (applied 2026-09-27)
| Setting | Value | Why |
|---|---|---|
| `ENABLE_APP_SANDBOX` | NO | Must spawn `xcodebuild`, `xcrun simctl` and `claude`, and read arbitrary project folders. [ADR-0006](adr/0006-no-app-sandbox.md) |
| `ENABLE_HARDENED_RUNTIME` | YES | Notarisation |
| `SWIFT_VERSION` | 6.0 | Strict concurrency |
| `MACOSX_DEPLOYMENT_TARGET` | 27.0 | Decision Q11 |

Sandbox off and hardened runtime are build settings, so the app has no entitlements file.

## Structure
The app project is `apps/macos/CrampetMac.xcodeproj` (target and scheme `CrampetMac`, product `Crampet.app`,
[ADR-0015](adr/0015-packages-and-apps-layout.md)); its `CrampetMac/` folder is only the composition root, which
builds the `Engine`, declares the scenes and commands, and hands the live services to the models. The UI lives in
the local package `packages/ui` (`CrampetUI`, [ADR-0014](adr/0014-macos-ui-package.md), D59), in four modules:
**DesignSystem** holds the tokens, styles and domain-free components, with a gallery that previews them;
**AgentFeed** holds the domain-free components of an agent session's feed (messages, traces, review cards, the
checklist, the docked composer; `AgentFeedGallery` previews them), for the Author screen now and the Heal screens
later; **Workspace** holds no views, only the window and session models, their pure reducers and the narrow service
protocols `Engine` conforms to; **Features** holds the screens, one folder each. Features → AgentFeed, Workspace
and DesignSystem → `packages/core`. DesignSystem and AgentFeed never import `Engine` or a domain module; only the composition root
and Workspace's conformances name `Engine`. The package's tests are in `packages/ui/Tests` and its recorded sessions
in `packages/ui/Fixtures/sessions/` (see Previews & tests). The root `Crampet.xcworkspace` opens this project with
`packages/core`, `packages/ui`, the CLI, the driver and the sample app in one window (#154).

## Scenes & navigation
- **`WindowGroup(for:)` keyed by a checkout's folder: one window per checkout** (D60). A `Project` is a checkout
  (D45), so two worktrees of one project can be open side by side, each with its own sessions, selection and
  inspector. macOS restores them on relaunch.
- **Switching checkouts.** Planned (#132): the project switcher at the sidebar's top, and ⌘K, list the project's
  checkouts, then recent projects; choosing one focuses or opens its window, ⌥ replaces the current window's
  checkout through the window's value binding. Window → Merge All Windows gives one tabbed window. Until then the
  sidebar's top shows only the window's checkout.
- **`Window("Welcome")`**: recent projects, Open…, Init, a doctor summary. It opens when no project window is open.
- **`Settings`**: appearance (Light / Dark / System, dark by default: D57, applied as `NSApp.appearance`, since
  `.preferredColorScheme(nil)` doesn't put back a window it forced). Planned: the default device and budgets. How
  agents sign in lives on each window's Agents screen (#197), next to the roles that use them.
- **Agents** (under Settings in every project window's sidebar, each agent program a row below it, #197,
  [ADR-0017](adr/0017-own-claude-login-by-default.md)): the agent programs (Claude Code; Codex with #198) and, per
  role, its agent and model, saved to `crampet.yaml` (`Engine.setAgent`, shared with the team and CI). Claude Code's
  page shows the sign-in order (agent variables, the Keychain's API key, the Claude account with its email and plan,
  the one in use marked), the login's directory (`~/.claude` by default, or another with a login of its own), the
  terminal command, the `claude` path, a test request, and the agent variables (the login shell's read-only, the
  ones set here, secrets in the Keychain, presets for Bedrock, Vertex and a base URL).
- **Commands:** Run ⌘R, Inspector ⌥⌘I, Cancel session ⌘. , New flow ⌘N; Command palette ⌘K is in the menus
  but disabled until the palette exists. Planned: Run again ⇧⌘R, the palette listing the same
  commands plus flows and checkouts, and a `MenuBarExtra` with live runs and proposals.
- **In a window:** a two-column `NavigationSplitView`. The sidebar shows the checkout and the palette's search field
  (disabled), then the project's places (Overview, Author, Flows, Runs, Heal Inbox, Environments), then a Settings section
  (Agents, and each agent program with a dot once it can sign in), above its sessions, each with a status dot (as
  Conductor lists workspaces). The detail has its own `NavigationStack` (Flows → flow → step). The `.inspector`
  holds context: the live device, a step's evidence, a session's cost. The selection is a `Route` on the window's
  model, restored with `@SceneStorage`.
- **Toolbar** (unified, the system's, flat over the columns: D56): breadcrumbs in place of the title, the
  environment and device pickers, New flow, Run, the inspector toggle. Planned:
  `visibilityPriority` deciding what overflows first.

## State & the Engine seam
Each session's model follows `engine.events(session)` from a view's `.task`, so leaving the screen cancels the
subscription (the session goes on in Engine), and resumes after the last sequence number it folded. It folds each
entry into a value-type view state with a pure reducer, which is what makes screens testable over recorded logs. A
run's fold is Engine's `RunProgress`, which `crampet run` prints from too, so the app and the CLI can't read one log
differently; the app's view state (`Sources/Workspace/Runs/RunViewState.swift`) wraps it and adds only what the app
needs.
- Workspace declares a narrow protocol per feature, and `Engine` conforms in the `Engine+*.swift` file next to each
  (`Sources/Workspace/*/`); its method names already match. The seam is owned by the app, as ports are owned by
  the context that needs them (ADR-0014), and the models take each as `some P`, stored as `any P`, so previews and
  tests swap in replays and fakes.
- The sidebar's sessions come from `Engine.sessions(of:limit:)`, read when the project opens and whenever the
  selection moves, as runs also start from the CLI. A session's screen follows its events whether it's past or live;
  replay is keyed by session id, as Engine is, and fails an unknown one with `INVALID_ARGS`.
- Debug ▸ Open Session Log… (debug builds) opens any session folder in a Recorded Session window, for a log Engine
  doesn't list (a copied one, or one run with `--artifacts-dir`). It replays the folder's `events.ndjson` through
  `Engine.recordedEvents(inSession:from:)`, so the app never imports Persistence.
- Welcome opens again when the last project window closes: on a window's close (`NSWindow.willCloseNotification`),
  not its content's `onDisappear`, which also fires when a window tab is hidden. A project window asked for without
  a checkout (the tab bar's +) opens Welcome and closes.
- `@State var model = RunModel(…)` is safe on macOS 27: `@State` is a macro there and creates an `@Observable`
  model once per view lifetime.

## Design system
`CrampetDesignSystem` holds every value a view uses; no view writes a literal color, size or radius. The values are
in `Sources/DesignSystem/Tokens/` and the asset catalog (`Sources/DesignSystem/Resources/Colors.xcassets`), whose doc
comments say what each token is for.
- **Color**: slightly cool neutrals with hairline borders instead of shadows, a primary button that's ink on light and a dark, accent-lit fill on dark, one accent
  (glacier teal: focus, links, agent activity, never status), and a separate semantic set (pass, fail or
  destructive, running, needs input). Each token has a designed dark and light value (D57), checked in both themes in
  the gallery, and is a `ShapeStyle` member, so call sites read like the system's (`.background(.surface)`).
- **Type** (D58): SF Pro and SF Mono through the system's `Font.TextStyle`s as they are, so the chrome's typeface
  applies everywhere; ids, selectors, YAML and logs are the same styles monospaced.
- **Space and shape:** Tailwind's 4 pt spacing scale (2, 4, 8, 12, 16, 24, 32), each step used as it is, a few
  named radii and capsules, 1 pt hairline borders. Shadows only on floating layers (palette, toasts, popovers).
- **Layout:** every page of the content column is a `Page` with a `PageHeader` (`Page.swift`), its groups are
  `Panel`s, titled or not (`Panel.swift`), and the sidebar and inspector label their groups with one `SectionLabel`,
  so a change to any of them reaches every screen.
- **Domain-free:** DesignSystem can't see the domain, so badges take its own status tone and selector grade, and
  Features maps session, run and step states to them; a run's verdict comes from Engine's `RunOutcome`, so the app
  and `crampet run` agree. Rows that need the domain live in Features. Tables are hand-built on a flat table
  surface, not SwiftUI's `Table`.

## Screens (v1)
1. **Welcome and projects** (#40). The Welcome window is this screen: `Engine.recentProjects()` (the index's projects whose
   folder still holds `.crampet`), Open…, Set Up Project… (a sheet: `inspect` shows the detection, the user picks the app,
   `initProject` writes `.crampet/` and opens the window) and the doctor panel (`doctor().checks()`, run when Welcome opens; its checks show as they finish,
   with each failure's hint: install Claude Code, sign in to Claude or set an API key, the Xcode version). The detection
   shows the kind, the evidence, and the schemes with their bundle ids.
2. **Overview.** Planned (a placeholder now): the project's flows, recent pass rate, selector debt and pending
   proposals; what needs attention (an agent's question, a proposal, weak selectors); recent runs.
3. **Author** (#41, first half). New Flow (the toolbar, the sidebar's +, ⌘N) opens it. A start form takes the
   intent in a composer, with an environment beside it; the device is the toolbar's. `Engine.startAuthoring`
   starts the session, which the window keeps while other places are on screen. The session is an agent feed
   (the AgentFeed module) folded from its events (`AuthoringViewState.feed`): your intent, then each agent's turn
   under its name (Planner, Operator, Synthesiser; Crampet for its own steps), with its steps folded into a trace
   that opens while it runs; your decisions as one-line notes; a divider per phase. One header line holds the
   intent, the flow and environment, the status and the model with the spend. The plan is a strip pinned above
   the feed: where it is while it's drafted and reviewed, then a checklist of its steps and the stages after
   the walk. The feed ends with what the session is doing
   or a card for what it waits on, and one docked composer replies, each button the `reply` the CLI's prompt
   sends (Approve and Save on ⌘↩; Stop while an agent works):
   - plan review: the card edits, reorders, adds or removes steps and answers questions (sent as `editPlan`); the
     composer sends it back with words (`revisePlan`) or approves it;
   - a question: the composer answers; the card's Allow Once allows the dangerous labels it names
     (`answer(confirming:)`), and Don't Allow answers no;
   - the walk's marked steps and proposed checks → Approve, or Send Back with feedback;
   - each verification run (`Run 2 of 3 passed`) and the verdict → Save / Discard; then the saved path, Show in Flows,
     Run It Now, and the composer starts the next flow.
   Stop (⌘.) ends it while an agent works, the header's Cancel while it waits; the inspector shows the live mirror and each agent's model and spend.
   Under the Operator's steps, a thumbnail of the screen each left (Engine keeps one per batch of tool calls, D71), which
   opens larger. Before the draft, the Synthesiser's turn lists what its pass changed in the deterministic draft (steps
   changed with their old intent, checks added, detours removed) and opens to the flow's text as a diff. Planned
   (the second half): video replay of the walk (#135), streamed agent text.
4. **Flows** (#42). A table (tags, steps, worst selector grade, last result, duration, with filters); a flow's Steps
   (intent, action, selector, grade, lock) and YAML tabs. The YAML editor checks the flow as it's typed and saves it
   in canonical form (no comments kept, O4); a flow's id can't be edited there. Drafts survive a visit to another
   place, as the window keeps the flows' model. Planned: a History tab, Export to Maestro and Run Flow (shown in a
   flow's header, disabled).
5. **Runs** (#43). The table lists every session of the project, newest first: started, what ran, result, flows
   passed, duration. Run in the toolbar (⌘R) runs every flow in the environment and on the device its two pickers
   hold (the environments `crampet.yaml` declares, the simulators from `Engine.simulators()`, by default the model it
   pins); New Run picks flows by hand or by tag. Both open the new session, whose page is the live progress: state
   rail, flows, the chosen flow's steps, the evidence files and the log. Its header carries the run's time, counting
   while the session has no end, and Cancel (⌘.), offered only for the runs this window started: only the `Engine`
   that started a session can stop it. The sidebar and the table list again whenever the session on screen changes
   phase, as the one read after launching runs before the session is indexed. Heal stays off until healing exists.
   A run whose process died shows as Abandoned (#186: Engine tells it from a live one by its session lock).
   Planned: JUnit export (M13), replay of a finished run (#136), and a progress bar (needs a run's flow count in its
   log).
   - **Evidence** (#193): a `Run | Evidence` tab picker under a session's header, kept from one session to the next.
     The session's files (`Engine.evidence(of:)`) are read again whenever another flow finishes, as a flow's files
     are written then. Each file's flow and step come from its D30 name, its intent from the log.
   - The tab opens with "Where it stopped" for each flow that didn't pass: the screenshot, the step and its error,
     the elements nearest to what it looked for (`SelectorMatcher.nearest`, which also searches system surfaces,
     as alerts are), and the last run that passed the flow (`lastGreenEvidence`). Compare shows the two snapshots
     side by side with the elements one has and the other doesn't.
   - Then every file grouped by flow in run order, passed flows folded; filters by kind and a search over flow,
     step, intent and path. ↑↓ move, Space opens Quick Look, double-click opens, the context menu adds Show in
     Finder and Copy Path. The inspector previews the chosen file: a snapshot as a wireframe (its match, or the
     nearest elements, marked) and its tree, a screenshot, a log's last 200 lines.
   - The nearest elements are the app's only: the runner's `TARGET_NOT_FOUND` message doesn't list them yet. The
     Debug menu's Recorded Session window keeps the plain list of paths.
6. **Heal inbox.** Planned (M11; a placeholder now, Engine's `proposals` / `accept` / `reject` come with it): triage
   class, confidence and rationale; the patch as a YAML diff with its invariant checks; before and after;
   verification runs; cost → Accept / Reject.
7. **Environments.** Planned (a placeholder now): each environment's variables and secrets, by name only.
8. **Agents** (#197, which superseded #44's Settings screen). Sign-in and a model per role, as listed under Scenes.
9. **Settings.** As listed under Scenes.

## Seeing the device
- **Live mirror** (D62): the inspector, and a larger focus view, show the device live during runs and authoring,
  from frames CrampetDriver streams on its loopback API. View-only in v1. No Screen Recording permission, and
  Simulator.app needn't be open. The driver captures off the main thread at ~7–8 fps (spike #134: a capture is
  ~100 ms whatever the size); the inspector uses 0.33×, the focus view 0.5×, and frames flow only while a mirror is
  visible. Driver command #141, `ScreenFrames` port #142, mirror view #143.
- **The mirror in the app** shows the newest frame under a LIVE badge (the measured frame rate in its tooltip), or
  "Waiting for device" before the first frame. It streams from a `.task`, so hiding the inspector or leaving the
  session cancels the stream. Enlarge opens a sheet at 0.5× (a sheet, not a window, per the notes below) and pauses
  the inspector's own stream meanwhile, so one capture serves the device. A session the sidebar lists as ended
  doesn't stream. `Engine` only streams sessions it started: for another process's run (`crampet run`) the mirror
  says "No live device".
- **Replay.** Planned (#136): every session records video (`artifacts/video.mp4`, #135), with its start time logged
  so any event's `at` maps to a video offset. The app replays a finished session like product session replay
  (Amplitude, FullStory): the video beside the session's events, with steps, flows and failures as markers on the
  scrubber; choosing an event seeks the video; ←/→ step through events. Step thumbnails come from the video
  (`AVAssetImageGenerator`), so runs don't pay for extra device screenshots (D26).

## Previews & tests
- Previews and app tests run against **recorded event logs** (D61): Workspace's replay services stream session
  folders from `packages/ui/Fixtures/sessions/` (copied from E2E runs), timed or all at once. Calls that return one
  answer (flows, doctor, checkouts) get small fakes.
- The fixtures cover a run whose flows all passed (`fixture-flows`, with frames the driver served at 0.33× for the
  mirror), a cancelled run, a session that ends in `error` before its run starts, and a run whose process died
  mid-step (no end in its log, so replay ends it `abandoned`). `fixture-flows` is copied from an E2E run of
  2026-10-17; recording it again is #151.
- `swift test --package-path packages/ui` runs the reducers. `authored-flow` is an authoring session recorded
  from Engine's scripted authoring test (fake device, scripted agents); heal logs are hand-written until those
  sessions exist. Record them again when `SessionEvent` changes (D46).
- The design system's gallery previews the tokens, styles and components in both themes.

## SwiftUI notes for macOS 27
- Used: `@State` as a macro (lazy `@Observable` models), `.inspector`, `@SceneStorage`, `WindowGroup(for:)`.
  Planned: `reorderable()` (plan review), `visibilityPriority` (toolbar overflow), item-bound `alert` /
  `confirmationDialog`, `\.backgroundProminence` for selection in custom rows.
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
