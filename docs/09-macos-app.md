# 09 — The app

> **Map** (read a section, not the file)
> - Principles · Structure (the UI crates) · Windows & navigation · State & the Engine seam · Design system ·
>   Screens (v1) · Seeing the device · The gallery & tests · Distribution

The app is a [GPUI](https://gpui.rs) app for macOS, Linux (Wayland and X11) and Windows
([ADR-0018](adr/0018-rust-rebuild-with-gpui.md)). The file keeps its old name, so links to it still work.

## Principles
- A thin front-end over `Engine`, linked in-process. If logic would be needed in CI, it belongs in `engine` or below.
- Every screen is a projection of engine events. The app can quit and reopen a session from its event log.
- Dark, quiet and keyboard-first: flat content surfaces, one accent, status that reads at a glance (D56–D58). Every
  command in a menu is also in the ⌘K palette (Ctrl K off macOS).

## Structure
Five crates ([13 §6](13-rust-rebuild.md#6-the-gpui-app), D59), so the reducers and the design system test without a
window:
- **`design-system`**: the tokens, styles and domain-free components.
- **`agent-feed`**: the domain-free components of an agent session's feed (messages, traces, review cards, the
  checklist, the docked composer), for the Author screen now and the Heal screens later.
- **`workspace`**: no GPUI, only the window and session models, their pure reducers and the narrow traits they ask
  `Engine` through.
- **`features`**: the screens, and what's inside a window.
- **`app`**: the composition root. It builds the `Engine`, makes the windows, menus and palette, keeps what outlives
  a window, and implements `workspace`'s traits over `Engine`.

`design-system` and `agent-feed` never depend on `engine` or a domain crate. The app isn't sandboxed: it spawns
`xcodebuild`, `xcrun simctl` and `claude`, and reads any project folder
([ADR-0006](adr/0006-no-app-sandbox.md)).

GPUI runs its own executors and `Engine` runs on tokio, so the app owns a tokio runtime and bridges `Engine`'s
streams into GPUI (`crates/app/src/bridge.rs`): dropping a call or a stream on the UI side stops its work, except a
write, which runs to its end. Quitting cancels the running sessions, which are logged as cancelled, waits a bounded
time for them, then stops the runtime, which kills every process tree still running (D75).

## Windows & navigation
- **One window per checkout** (D60). A `Project` is a checkout (D45), so two worktrees of one project can be open
  side by side, each with its own sessions, selection and inspector. What's restored on relaunch (the open windows,
  each one's route and inspector, the appearance) is `app.json` in the store, so a `CRAMPET_STORE` has its own.
- **Switching checkouts.** Planned (#132): the project switcher in the title bar, and ⌘K, list the project's
  checkouts, then recent projects. Until then the title bar shows only the window's checkout.
- **Welcome**: recent projects, Open…, Init, a doctor summary. It opens when no project window is open.
- **Settings**: appearance (Light / Dark / System, dark by default: D57), and "Keep the simulator ready between runs"
  (on by default, kept in the machine's `settings.json`; the app's runs then share a driver until the project's
  window closes, [ADR-0019](adr/0019-keep-the-driver-between-runs.md), and `crampet` commands share one of their own,
  [ADR-0020](adr/0020-a-background-service-for-the-driver.md)). Planned: the default device and budgets.
  How agents sign in lives on each window's Agents screen (#197), next to the roles that use them.
- **Agents** (a place in every project window's sidebar; the status bar opens Claude Code's page, #197,
  [ADR-0017](adr/0017-own-claude-login-by-default.md)): the agent programs (Claude Code; Codex with #198) and, per
  role, its agent and model, saved to `crampet.yaml` (`Engine::set_agent`, shared with the team and CI). Claude
  Code's page shows the sign-in order (agent variables, the stored API key, the Claude account with its email and
  plan, the one in use marked), the login's directory (`~/.claude` by default, or another with a login of its own),
  the terminal command, the `claude` path, a test request, and the agent variables (the login shell's read-only, the
  ones set here, secrets in the OS's credential store, presets for Bedrock, Vertex and a base URL).
- **Commands** are declared once (`crates/app/src/commands.rs`), with their keys, the menu bar and what the palette
  lists. GPUI draws a menu bar only on macOS: elsewhere the keys and the palette do its work.
- **In a window:** the sidebar shows the project's places (Overview, Author, Flows, Runs, Heal Inbox, Environments,
  Agents) above its latest sessions, one line each with a status dot (as Conductor lists workspaces). The inspector holds context: the live
  device, a step's evidence, a session's cost. The selection is a `Route` on the window's model.
- **Bars** (D83). The title bar holds the project, the environment, device and recording pickers, New Flow and Run; the status
  bar holds the checkout's path, Claude Code's sign-in, Settings and the panes' toggles. On macOS the title bar is the
  app's own, under the traffic lights, and a window without one (Welcome, Settings, a recorded session) gets a strip
  with its title. Elsewhere each window has the OS's title bar above; where a Wayland compositor draws none (GNOME),
  the app draws it. A page opened inside another starts its header with the way back (`Flows ›`).

## State & the Engine seam
Each session's model follows `Engine::events` for as long as its view is on screen, so leaving the screen cancels the
subscription (the session goes on in Engine), and resumes after the last sequence number it folded. It folds each
entry into a value-type view state with a pure reducer, which is what makes screens testable over recorded logs. A
run's fold is Engine's `RunProgress`, which `crampet run` prints from too, so the app and the CLI can't read one log
differently; the app's view state (`crates/workspace/src/runs/view_state.rs`) wraps it and adds only what the app
needs.
- `workspace` declares a narrow trait per feature, owned by the app as ports are owned by the crate that needs them;
  `app` implements each as one `Engine` call, and tests and the gallery swap in replays and fakes.
- The sidebar's sessions come from `Engine::sessions`, read when the project opens and whenever the selection moves,
  as runs also start from the CLI. A session's screen follows its events whether it's past or live; replay is keyed
  by session id, as Engine is, and fails an unknown one with `INVALID_ARGS`.
- Debug ▸ Open Session Log… (debug builds) opens any session folder in a Recorded Session window, for a log Engine
  doesn't list (a copied one, or one run with `--artifacts-dir`). It replays the folder's `events.ndjson` through
  `Engine`, so the app never depends on `persistence`.
- **The log** is `app.log` in the store (`CRAMPET_STORE` moves it), beside `app.json`: the app's warnings and errors,
  which nobody sees on stderr from the Dock. Each file stops at 1 MiB and starts over, keeping one `app.log.1`, so it
  never takes more than 2 MiB. Help ▸ Open Log File, or the palette's Open Log File, opens it in the OS's default
  app. Messages are the redacted text of `CrampetError`s; the setup is `crates/app/src/log.rs`. The CLI keeps stderr.
- Welcome opens again when the last project window closes; the app decides when to quit.

## Design system
`design-system` holds every value a view uses; no view writes a literal color, size or radius. The values are in
`crates/design-system/src/tokens/`, whose doc comments say what each token is for.
- **Color**: slate neutrals with the canvas the deepest pane, hairline borders instead of shadows, a primary button that's a tint of the accent, one accent
  (glacier teal: focus, links, agent activity, never status), and a separate semantic set (pass, fail or
  destructive, running, needs input). Each token has a designed dark and light value (D57), checked in both themes in
  the gallery; a test holds every ink to WCAG AA on the panes it's read on.
- **Type** (D83): the system's UI font on each OS at 13 pt and below for everything but a window's own title; ids,
  selectors, YAML and logs are the same styles in Lilex, bundled so code looks the same everywhere.
- **Space and shape:** Tailwind's 4 pt spacing scale (2, 4, 8, 12, 16, 24, 32), each step used as it is, a few
  named radii and capsules, 1 pt hairline borders. Shadows only on floating layers (palette, toasts, popovers).
- **Layout:** every page of the content column is a `Page` with a `PageHeader`. Pages of rows are flush, edge to edge;
  pages of settings keep a readable width, with their groups in `Panel`s, and the sidebar and inspector label their groups with one `SectionLabel`, so a change to any of them reaches
  every screen.
- **Domain-free:** the design system can't see the domain, so badges take its own status tone and selector grade, and
  `features` maps session, run and step states to them; a run's verdict comes from Engine's `RunOutcome`, so the app
  and `crampet run` agree. Rows that need the domain live in `features`.

## Screens (v1)
1. **Welcome and projects** (#40). The Welcome window is this screen: `Engine::recent_projects` (the index's projects whose
   folder still holds `.crampet`), Open…, Set Up Project… (a sheet: `inspect` shows the detection, the user picks the app,
   `init_project` writes `.crampet/` and opens the window) and the doctor panel (`Engine::doctor`'s checks, run when Welcome opens; its checks show as they finish,
   with each failure's hint: install Claude Code, sign in to Claude or set an API key, the Xcode version). The detection
   shows the kind, the evidence, and the schemes with their bundle ids.
2. **Overview.** Planned (a placeholder now): the project's flows, recent pass rate, selector debt and pending
   proposals; what needs attention (an agent's question, a proposal, weak selectors); recent runs.
3. **Author** (#41, first half). New Flow (the title bar, the sidebar's +, ⌘N) opens it. A start form takes the
   intent in a composer, with an environment beside it; the device is the title bar's. `Engine::start_authoring`
   starts the session, which the window keeps while other places are on screen. The session is an agent feed
   (the `agent-feed` crate) folded from its events: your intent, then each agent's turn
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
     (an answer that confirms them), and Don't Allow answers no;
   - the walk's marked steps and proposed checks → Approve, or Send Back with feedback;
   - each verification run (`Run 2 of 3 passed`) and the verdict → Save / Discard; then the saved path, Show in Flows,
     Run It Now, and the composer starts the next flow.
   Stop (⌘.) ends it while an agent works, the header's Cancel while it waits; the inspector shows the live mirror and each agent's model and spend.
   Under the Operator's steps, a thumbnail of the screen each left (Engine keeps one per batch of tool calls, D71), which
   opens larger. Before the draft, the Synthesiser's turn lists what its pass changed in the deterministic draft (steps
   changed with their old intent, checks added, detours removed) and opens to the flow's text as a diff. Planned
   (the second half): replay of the walk (authoring records no frame track yet), streamed agent text.
4. **Flows** (#42). A table (tags, steps, worst selector grade, last result, duration, with filters); a flow's Steps
   (intent, action, selector, grade, lock) and YAML tabs. The YAML editor checks the flow as it's typed and saves it
   in canonical form (no comments kept, O4); a flow's id can't be edited there. Drafts survive a visit to another
   place, as the window keeps the flows' model. Planned: a History tab, Export to Maestro and Run Flow (shown in a
   flow's header, disabled).
5. **Runs** (#43). The table lists every session of the project, newest first: started, what ran, result, flows
   passed, duration. Run in the title bar (⌘R) runs every flow in the environment and on the device its pickers
   hold (the environments `crampet.yaml` declares, the simulators from `Engine::simulators`, by default the model it
   pins), and records the screen unless the Recording picker is Off; the pickers last as long as the window. New Run picks flows by hand or by tag. Both open the new session, whose page is the live progress: state
   rail, flows, the chosen flow's steps, the evidence files and the log. Its header carries the run's time, counting
   while the session has no end, and Cancel (⌘.), offered only for the runs this window started: only the `Engine`
   that started a session can stop it. The sidebar and the table list again whenever the session on screen changes
   phase, as the one read after launching runs before the session is indexed. The run records `crampet.yaml`'s heal
   mode.
   A run whose process died shows as Abandoned (#186: Engine tells it from a live one by its session lock).
   Planned: JUnit export (M13) and a progress bar (needs a run's flow count in its
   log).
   - **Evidence** (#193): a `Run | Evidence` tab picker under a session's header, kept from one session to the next.
     The session's files (`Engine::evidence`) are read again whenever another flow finishes, as a flow's files
     are written then. Each file's flow and step come from its D30 name, its intent from the log.
   - The tab opens with "Where it stopped" for each flow that didn't pass: the screenshot, the step and its error,
     the elements nearest to what it looked for (`SelectorMatcher`'s nearest, which also searches system surfaces,
     as alerts are), and the last run that passed the flow (`Engine::last_green_evidence`). Compare shows the two snapshots
     side by side with the elements one has and the other doesn't.
   - Then every file grouped by flow in run order, passed flows folded; filters by kind and a search over flow,
     step, intent and path. ↑↓ move, Space opens Quick Look, double-click opens, the context menu adds Show in
     Finder and Copy Path. The inspector previews the chosen file: a snapshot as a wireframe (its match, or the
     nearest elements, marked) and its tree, a screenshot, a log's last 200 lines.
   - The nearest elements are the app's only: the runner's `TARGET_NOT_FOUND` message doesn't list them yet. The
     Debug menu's Recorded Session window keeps the plain list of paths.
6. **Heal inbox** (#53). The sidebar counts the proposals that can be accepted. The inbox lists the project's
   heals in three groups: to review (pending proposals), working, and past ones (superseded included), with why a heal has
   no repair under its flow. A row opens the heal's page: Accept and Reject while nobody has decided (Accept is off
   once superseded, and Reject stays); the cost; the triage; per repaired flow file, why, what the patch invariants hold and the YAML
   diff; the screen where the flow stopped and the repaired step's screen; and each run of the failed flow, with the
   last run's picture per step. A heal records no frame track, so there is no video; a picture its log announced and
   the folder lacks is said to be gone. The list is read again every 2 s while the inbox shows or a heal works, as
   heals also start and are decided from the CLI. An open heal's page follows its log (`HealViewState`).
   A card with nothing to show isn't drawn: a promoted fallback's page says it needed no runs (D87).
   - **After a run** the window started, passed or not, it calls `Engine::promote_fallbacks` (a failure is only
     logged). It then asks `Engine::automatic_heal_requests` what the run's heal mode wants healed
     and starts each (they run one after another, ADR-0021); a heal this window started has Cancel (⌘.). A heal
     that can't start (Claude Code isn't found, say) is a line on the inbox, not an alert. In `auto` too the app only proposes: it doesn't apply on its own.
7. **Environments.** The services the project's simulator goes without (D84): the fast mode, and a switch for each with
   what an app needs it for, saved to `crampet.yaml` at once. Planned: each environment's variables and secrets, by
   name only.
8. **Agents** (#197, which superseded #44's Settings screen). Sign-in and a model per role, as listed under Scenes.
9. **Settings.** As listed under Scenes.

## Seeing the device
- **Live mirror** (D62): the inspector, and a larger focus view, show the device live during runs and authoring,
  from frames CrampetDriver streams on its loopback API. View-only in v1. No Screen Recording permission, and
  Simulator.app needn't be open. The driver captures off the main thread at ~7–8 fps (spike #134: a capture is
  ~100 ms whatever the size); the inspector uses 0.33×, the focus view 0.5×, and frames flow only while a mirror is
  visible. Driver command #141, `ScreenFrames` port #142, mirror view #143.
- **The mirror in the app** shows the newest frame under a LIVE badge (the measured frame rate in its tooltip), or
  "Waiting for device" before the first frame. Its stream is owned by its view, so hiding the inspector or leaving the
  session cancels it. Enlarge opens a sheet at 0.5× and pauses
  the inspector's own stream meanwhile, so one capture serves the device. A session the sidebar lists as ended
  doesn't stream. `Engine` only streams sessions it started: for another process's run (`crampet run`) the mirror
  says "No live device".
- **Replay** (#136): a finished run session's Replay tab (Run | Evidence | Replay; Runs' replay button opens it)
  plays its frame track ([08 §3.1](08-interfaces.md#31-the-frame-track)) like product session replay (Amplitude,
  FullStory): the picture in the device's glass, a scrubber with each flow, step, warning and failure marked
  (failures in the fail colour), and the events beside it. Choosing an event seeks to it; ←/→ step through events,
  Space plays and pauses, J/K/L slow down, pause and speed up. A step's thumbnail is the picture taken for its end,
  so runs pay for no extra screenshots (D26). The app has no video decoder (D81).
  - The timeline (`workspace`'s `ReplayTimeline`) seeks by time, never by a step's start line: a step ends at its
    result's picture and starts its duration before, kept after the event before it, so a step's start shows the
    screen the previous step left even where its start picture is older (§3.1).
  - The inspector shows the step at the playhead with its result and its snapshot as a wireframe: the exact
    evidence, where a picture is only near its moment. A session with no track (one from before #135) shows each
    step's snapshot in place of the picture; the scrubber still steps through its events.
  - What the log holds before `runStarted` (the build, the boot) isn't replayed, but for its warnings, which show at
    the start.
  - Pictures are read as they're needed: the steps' thumbnails, and those just behind and ahead of the playhead, the
    playhead's own first. Those far from it are dropped, so a long run's track never sits in memory whole.

## The gallery & tests
- The **gallery** (`cargo run -p crampet-gallery --bin gallery`) stands in for previews (D61, D67): every component
  and screen in each of its states, in both themes, over recorded data. With the `screenshots` feature,
  `gallery --screenshots <dir>` draws each page into a PNG.
- The gallery and the tests run against **recorded event logs** in `fixtures/recordings/sessions/`, copied from E2E
  runs, replayed timed or all at once. Calls that return one answer (flows, doctor, checkouts) get small fakes.
- The recordings cover a run whose flows all passed (`fixture-flows`, with frames the driver served at 0.33× for the
  mirror), a cancelled run, a session that ends in `error` before its run starts, and a run whose process died
  mid-step (no end in its log, so replay ends it `abandoned`). `fixture-flows` is copied from an E2E run of
  2026-10-17; recording it again is #151.
- `frame-track` is an E2E run of one fixture flow (2026-12-13) with its frame track
  ([08 §3.1](08-interfaces.md#31-the-frame-track)), for the replay view. `failed-step` is an E2E run of two flows
  (2026-12-13) whose first fails at its last step (a temporary flow tapping an "Edit profile" button that isn't
  there), with every step's snapshot, the divergence's files and the track (its driver log left out, as it names
  the machine's paths); the gallery also shows it without its track, for the snapshot fallback.
- `authored-flow` is an authoring session recorded from Engine's scripted authoring test (fake device, scripted
  agents); heal logs (`healed-step`, `heal-needs-human`, `promoted-fallback`) are hand-written while no real heal is recorded. Record them again when `SessionEvent` changes (D46).
- The reducers are `workspace`'s tests; the windows' tests drive GPUI without a screen, and CI opens the app on each
  OS and uploads screenshots.

## Distribution (open source, MIT)
- `scripts/package.sh` builds `Crampet.app`, a `.deb` and an AppImage, or an MSI (D82);
  [packaging/README.md](../packaging/README.md) has the layouts. They're unsigned until M13.
- Planned (M13): GitHub releases with a Developer ID-signed, notarised `.app`, a signed Windows installer and Linux
  packages; a Homebrew cask for the app and a formula for the CLI; updates.
- The built iOS driver (the `.xctestrun` and its products) ships inside the macOS app bundle
  (`Contents/Resources/driver/`), built by the release pipeline with the Xcode the release supports, so there is no
  build on first use (D55, amended 2026-10-19; #138). `doctor` compares the Xcode the products were built with against
  the selected one and warns on a mismatch. The app carries its own `crampet` (`Contents/Helpers/`). The layout
  packages follow is in [05 Where the driver is](device-layer/ios.md#where-the-driver-is).
