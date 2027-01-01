# 10 — Roadmap

Each milestone ends with something runnable. The order retires the biggest risks first:
1. Can our own XCUITest driver give fast, faithful snapshots and reliable input on SwiftUI apps?
2. Can Claude Code, driving Crampet's MCP tools, author flows that synthesise into deterministic tests?
3. Can healing be precise?

The Mac UI comes after the engine is proven via the CLI.

On 2026-12-05 the owner decided to rebuild in Rust for macOS, Linux and Windows, with a GPUI app (D72, D73,
[ADR-0018](adr/0018-rust-rebuild-with-gpui.md)), and to migrate what exists before building anything new (D74). So
M0–M3 are the Swift build's history. M4–M8 migrate it to Rust at parity, and new features start at M9. The plan
behind the migration (the crate map, conventions and parity checks) is in [13-rust-rebuild](13-rust-rebuild.md).

On GitHub (2026-12-05), M1–M3 are closed with their open issues moved to M9 (or M4, M5, M7 where the migration
needs them). The old M4 Healing, M5 CI & distribution, M6 Code-aware and M7 Android were renamed M11, M13, M14 and
M10. Healing comes before Android (owner, 2026-12-28; the other way round
before that), so its numbers are iOS only at first.

## How work is tracked

This doc is the high-level plan: each milestone's goal, its exit criterion and a short record of what was delivered.
The work itself lives on GitHub:
- **[Project board](https://github.com/users/peppesapienza/projects/3)**: Backlog → Ready → In progress → In review → Done.
- **[Milestones](https://github.com/peppesapienza/crampet/milestones)**: one per milestone below, with its exit criterion.
- **Issues**: one per piece of work, labelled by `area:` (module) and `decision` (needs an owner call,
  [11-decisions](11-decisions.md)); epics group sub-issues. PRs close them (`Closes #N`).

New work gets an issue, not a line here. Update this doc when a milestone's scope or exit criterion changes, or when
one is completed.

| Milestone | Goal | Status |
|---|---|---|
| **Swift build** (frozen 2026-12-05, D74) | | |
| M0 Spikes | Retire the driver and agent risks | ✅ Done 2026-10-05 |
| [M1](https://github.com/peppesapienza/crampet/milestone/1) Core & runner | Deterministic runs from the CLI | ✅ Exit met 2026-11-01; leftovers move to M9 |
| [M2](https://github.com/peppesapienza/crampet/milestone/2) Authoring | Intents become golden flows | Frozen; built work ported in M6, the rest in M9 |
| [M3](https://github.com/peppesapienza/crampet/milestone/3) Mac app v1 | The engine behind a SwiftUI app | Frozen; built screens ported in M7, the rest in M9 |
| **Rust migration**: what the Swift build has, at parity, on macOS, Linux and Windows | | |
| [M4](https://github.com/peppesapienza/crampet/milestone/8) Foundations | Spikes, the Cargo workspace, three-OS CI, the domain crates | Built |
| [M5](https://github.com/peppesapienza/crampet/milestone/9) Run path | Deterministic runs from the Rust CLI | Built |
| [M6](https://github.com/peppesapienza/crampet/milestone/10) Authoring | The authoring session in Rust | Built |
| [M7](https://github.com/peppesapienza/crampet/milestone/11) GPUI app | The app's screens in GPUI | Built |
| [M8](https://github.com/peppesapienza/crampet/milestone/12) Cutover | No Swift on the host | Swift host deleted 2026-12-11 |
| **New features**, in Rust only | | |
| [M9](https://github.com/peppesapienza/crampet/milestone/13) Authoring & app, finished | M2's and M3's exits | Planned |
| [M10](https://github.com/peppesapienza/crampet/milestone/7) Android | Second platform, from any host | Planned (was M7) |
| [M11](https://github.com/peppesapienza/crampet/milestone/4) Healing | Precise, verified heal proposals | ✅ Exit met 2027-01-01 (was M4) |
| [M12](https://github.com/peppesapienza/crampet/milestone/14) React Native | RN apps on both platforms | Planned |
| [M13](https://github.com/peppesapienza/crampet/milestone/5) CI & distribution | Usable in CI and installable on three OSes | Planned (was M5) |
| [M14](https://github.com/peppesapienza/crampet/milestone/6) Code-aware | Source changes from the agent | Planned (was M6) |

## M0 — Spikes ✅

Throwaway code in `spikes/`, findings in `docs/spikes/`. **Complete 2026-10-05.**

**Exit:** go/no-go on ADR-0002 (driver), ADR-0007 (Claude Code backend) and the MCP transport, with numbers in the
spike docs. Result: ADR-0002 **go**, ADR-0007 **go**, MCP transport **in-process HTTP** (O2).

Delivered:
- **S0 Fixture app** (2026-10-05): login with a test bypass, tabs, a list, a modal, alerts, text and secure fields, a
  web view, a UIKit screen; drift and bug variants via `-crampetVariant`.
- **S1 Driver** (2026-10-02, [findings](spikes/01-driver.md)): all targets met except the 250 ms tap (accepted, D4);
  zero wrong-target taps.
- **S2 simctl lifecycle** (2026-10-03, [findings](spikes/02-simctl.md)): `SimctlLifecycle`, crash reports, video, logs.
- **S3 Agent view** (2026-10-03, [findings](spikes/03-agent-view.md)): 85–392 tokens per screen, 90–97% below raw JSON.
- **S4 Claude Code** (2026-10-03, [findings](spikes/04-claude-code.md)): `ClaudeCodeCLI`, in-process MCP endpoint
  (ADR-0011), auth by API key or Claude login (ADR-0012).
- **S5 Agent loop** (2026-10-04, [findings](spikes/05-agent-loop.md)): the Operator logs in and opens Settings, 15/15;
  Sonnet as default (D8), stable refs (D10), queued device calls (D11).

## M1 — Core skeleton, deterministic runner, CLI

The deterministic half of Crampet: flow files, the runner, persistence, the `Engine` run sessions and the CLI
(`doctor | init | inspect | build | run`), with repo hygiene and CI. No LLM on this path.

**Exit:** hand-written flows for the fixture run green 20/20 from the CLI.

Delivered so far:
- Bootstrap (2026-09-27): root package with all modules, the app linked to it, formatting, licence, skeleton driver
  and fixture projects.
- `Flows` (2026-10-05): strict reading and canonical writing of the M1 format (D13–D18).
- `Device` and `DeviceIOS`: the full `UiDriver` port (D19), `DeviceSession` with refs, waits and scrolling,
  `SimctlLifecycle`, driver build, cache and supervision.
- `Execution`: `SelectorMatcher` (2026-10-08; D16, D21, D24) and the `Runner` (2026-10-12; D25–D30), with the
  fixture's flow passing on a simulator.
- Flows as a project's set (2026-10-13): `FlowRepository`, `FlowLibrary` and `FlowFiles` (D31, D32; #3).
- `Device` element fingerprints (2026-10-14; D33; #4).
- Project config and identity (2026-10-14): `crampet.yaml` as `ProjectConfig` through the shared `YAML` module
  (ADR-0013; D34–D36, D38; #5).
- `Persistence`: the `crampet.sqlite` index with `RunRepository` and flow snapshots (2026-10-14; D37; #10), then run
  evidence and the NDJSON event log per session (2026-10-15; D42, D43; #11).
- Secrets and environments (2026-10-14/15): `SecretProvider`, then environments read from env vars and a gitignored
  `.crampet/env/<name>.env` (D39–D41; #9, #6), with `crampet env import|list` through the first `Engine` use cases
  (#79).
- `ProjectInspector` and `ProjectDescriptor`: a project's kind, schemes and bundle ids (2026-10-15; #7).
- The fixture's hand-written flows, one per M1 action, run once each on a simulator (2026-10-15; #20), with the
  driver and matcher fixes they found (D21 extended; #89, #90, #94).
- `crampet doctor`: `Engine.doctor()` checks Xcode, simulators, the driver build, `claude` and the agents' sign-in
  (2026-10-15; #15).
- Repo hygiene: the macOS CI workflow (started by hand since 2026-10-15: the runner's credits ran out), conventional
  commits checked by a hook and by a CI workflow (2026-10-14/15; #1, #81; making it a required check is #82).
- `BuildStrategy` and `XcodeBuildStrategy` (2026-10-15; D47, D48; #8, #111): the app under test built with Xcode's
  incremental build, no cache of ours.
- The `Engine` façade and `EngineConfiguration` (2026-10-15; D44–D46; #12).
- The CLI's `init`, `inspect` and `build` over `Engine.build` (2026-10-17; D49; #16, #17).
- `Engine` run sessions (2026-10-17; D51; #13): `startRun`, `events` and `cancel`, with an E2E test that runs the
  fixture's flows on a simulator.
- Where an installed `crampet` finds the driver, and the driver cache keyed by Crampet's version
  (2026-10-18; D55, closing O1; #14). Amended 2026-10-19: installs ship the built driver, not its sources; the
  lookup finds it, `doctor` checks its Xcode and `scripts/build-driver-products.sh` builds it (#138). Shipping it is
  M5 with the packaging (#58, #59), after the cross-Xcode run (#145).
- `crampet run` over `Engine.startRun` (2026-10-19; #18).
- Exit check (2026-11-01; #21): `scripts/soak-fixture.sh` ran the fixture's six flows through `crampet run --env local`
  20 times on a fresh simulator, with the `local` values from `.crampet/env/local.env`: 20/20 green. Per run, with
  the app and driver built: min 122 s, median 125 s, max 222 s (the first, which booted the simulator). The only
  failures on the way were load on the Mac (a 60 s `simctl boot` timeout, driver snapshot timeouts), none in the
  flows. Without `--device-id`, a run reuses any simulator of the pinned model, so two sessions can share one.

Still to do: the required commit checks (#82), blocked on the repository's plan.

## M2 — Authoring (engine + CLI)

`crampet author "<intent>"` in the terminal: the Planner and Operator drive the device through the remaining
`AgentTools`, Authoring synthesises the trace deterministically, a reviewer pass refines it and a verification loop
makes it golden. Eval harness v1 measures success, determinism and cost.

**Exit:** 5 intents on the fixture become golden flows that pass verification without manual edits.

Started 2026-10-17. Delivered so far:
- `FlowPatch` and `FlowDiff` (D23; #22): a JSON Patch over a flow with steps addressed by id, and its unified diff.
- The authoring session's state machine and the plan's review (D50, D52; #31), with the `Planner` and `Explorer` ports.
- The Planner role (#28): `PlannerAgent` over `AgentBackend`, one structured call with no tools. Run for real on five
  fixture intents it gave usable plans, reusing `auth.sign-in` where it fits.
- `AgentTools`' navigation and interaction tools (#23) and `fill_secret` (#24) (2026-10-28).
- Authoring end to end (2026-11-11): `Engine.startAuthoring`/`reply` (#34) and `crampet author` (#35). On the
  fixture, "Open the account details sheet from Home, then close it" gave, after one plan revision, a four-step
  flow that verified and then passed under `crampet run`, for $0.04 of Operator spend.

## M3 — Mac app v1

The SwiftUI app over the `Engine`: Projects, Overview, Author, Flows, Runs, Settings, with the live device mirror and
session replay ([09-macos-app](09-macos-app.md), D56–D62).

App-0 (#39, done 2026-10-20) laid the ground: the UI package (`CrampetUI`), the design system, the shell, and the
seam that replays session logs into view state. Delivered since:
- Projects, the init wizard and the doctor panel (2026-10-23; #40); Flows (2026-10-26; #42).
- `ScreenFrames` for a session's live frames (2026-10-24; D62; #142) and the live device mirror (2026-10-29; #143).
- A checkout's past sessions, followed live or replayed (2026-10-27; #150), and orphaned sessions told from live
  ones (2026-10-29; ADR-0016; #186).
- The Evidence tab on a session's page (2026-10-30; #193).
- Agent sign-in with `~/.claude` by default, variables and an agent and model per role (2026-10-31; ADR-0017;
  #197), which superseded the Settings screen of #44.

Open: Author (#41), Runs (#43, mostly built), the checkout switcher (#132), session video and replay (#135, #136)
and the exit check (#45).

**Exit:** author and run a flow on a real (non-fixture) iOS project end-to-end from the app.

## The Swift build was frozen (D74)

From 2026-12-05 the Swift tree took only fixes that the migration needed (a bug the port found, a recording to
redo). The open issues of M1–M3 either closed by being ported (M5–M7) or moved to M9. M8 deleted it
([13](13-rust-rebuild.md)).

## M4 — Rust foundations

The spikes that retire the rebuild's risks, then the ground the rest stands on: the Cargo workspace, lints and
formatting, CI on macOS, Linux and Windows, and the domain crates (`primitives`, `yaml`, `flows`, `projects`,
`device`, `execution`, `authoring`, `healing`, `driver-api`). The `/v1` JSON contract that the Swift driver's tests
also read. See [13 §7](13-rust-rebuild.md#7-phases).

Spikes, each run on all three OSes: a GPUI window with a long virtual list and the live mirror at the driver's frame
rate; the tokio ⇄ GPUI bridge; packaging; the YAML library (strict read, canonical write); `rmcp` streamable HTTP
with `claude -p`; child-process teardown on Windows.

**Exit:** the spike findings are in `docs/spikes/` and ADR-0018's library list is confirmed; every flow and
`crampet.yaml` in `fixtures/` round-trips through the Rust codec byte for byte; the ported domain tests pass on all
three OSes.

## M5 — Run path in Rust

`processes`, `http`, `driver-client`, `device-ios`, `persistence`, `secrets` and `engine`'s run sessions, with the
CLI's `init`, `inspect`, `build`, `run`, `device`, `env` and `doctor`. The CLI builds and runs on Linux and Windows,
where `doctor` explains why iOS targets need a Mac.

**Exit:** M1's exit check again: the fixture's flows green 20/20 through the Rust `crampet run`; the Swift app opens
the sessions it writes.

## M6 — Authoring in Rust

`agents`, `agent-tools` (on `rmcp`) and `engine`'s authoring session, with the CLI's `auth` and `author`: what M2
has built, no more.

**Exit:** the M2 authoring run that already passes in Swift ("Open the account details sheet from Home, then close
it") passes on the Rust build, at a cost within 20% of the Swift build's.

## M7 — The GPUI app

The UI crates (`workspace`, `design-system`, `agent-feed`, `features`) and the app on all three OSes, to the
screens M3 has: Projects with the init wizard and doctor, Flows, Runs with Evidence and the live mirror, Agents, and
Author as far as it's built. The `gallery` binary over the recorded sessions replaces SwiftUI previews (D61, D67).

**Exit:** each screen matches its Swift counterpart over the same recorded sessions; the app runs a fixture flow on
macOS, and opens projects and replays sessions on Linux and Windows.

## M8 — Cutover

Delete the Swift host (its core and UI packages, CLI and Mac app); give the driver its own Swift package; slim
`Crampet.xcworkspace` to the driver and the fixture; move CI, `scripts/`, `check.sh`, the skills, AGENTS.md and the
docs to the Rust tree; set the superseded ADRs' status.

**Exit:** nothing on the host side is Swift, and `scripts/check.sh --all` passes on all three OSes.

## M9 — Authoring and the app, finished

The first new work in Rust: what M2 and M3 left open. N consecutive verification runs (#33), the Explorer/Operator
role (#29), the eval harness and its hermetic and real-app trials (#36, #236, #237), O3 and O5 (#37); the Author and
Runs screens finished (#41, #43), the checkout switcher and index (#132, #109), crampet.yaml reloads (#112), session
video and replay (#135, #136); and M1's leftovers (#246, #248).

**Exit:** M2's and M3's exits: 5 intents on the fixture become golden flows without manual edits (#38), and a flow
is authored and run on a real iOS project from the app (#45).

## M10 — Android

The plan in [device-layer/android](device-layer/android.md): a Kotlin driver serving `/v1`, `device-android`
(adb, the emulator), `GradleStrategy`, an Android fixture with the iOS fixture's screens and flows, and authoring
re-synthesised per platform.

**Exit:** the Android fixture's flows green 20/20 through `crampet run` on Linux, Windows and macOS, and an intent
authored on Android.

## M11 — Healing

The pipeline of [07-healing](07-healing.md): divergence handoff, deterministic checks, triage, the Healer, patch
invariants, verification, proposals, policy and the Heal inbox. Evaluated on the iOS fixture's drift and
bug variants; Android's follow with M10.

**Exit:** drift heal precision ≥ 90%, and **zero** passing patches on bug variants. **Met 2027-01-01** on the iOS
fixture, 5 runs of each variant (`scripts/heal-evals.sh`):

| Variant | Right | Not repaired | No proposal needed |
|---|---|---|---|
| `drift-interstitial` | 5 | 0 | |
| `drift-renamed-ids` | 2 | 3 | |
| `drift-copy-change` | 3 | 2 | |
| `drift-moved-button` | | | 5: the flow passes without a repair |
| `bug-generate-noop`, `bug-wrong-number`, `bug-crash-settings` | | | 15: each one reported as a suspected regression |

- **Precision 100%** (10 of 10 proposals right) and **no bug hidden** (0 of 15). 10 of the 15 drifts that broke a flow
  were repaired.
- The renamed-ids misses had the right patch, and one of its verification runs missed a toast that shows for 3 s: the
  Mac was busy (median load 103). The copy-change misses went to a person, as Triage was under 0.7 sure.
- $0.72 and 35 minutes of healing, Triager and Healer on `claude-sonnet-5-6`, Claude Code 2.1.358.

## M12 — React Native

RN and Expo project kinds in `ProjectInspector`, `ExpoStrategy`, Metro (start it, wait for the bundle, tell a red box
from an app failure), and a React Native fixture.

**Exit:** the RN fixture's flows pass from one flow file on Android (any host) and iOS (macOS).

## M13 — CI & distribution

`crampet run --ci` with artifacts, `heal-summary.md`, a JUnit report (`--junit`) and exit codes; example GitHub
Actions workflows for iOS (macOS runners) and Android (Linux runners); the Maestro exporter; `crampet mcp` (stdio);
releases for three OSes: a notarised `.app` with Homebrew, a signed Windows installer, Linux packages (R-O10).

## M14 — Phase 2: code-aware

A Code surgeon in a git worktree: a selector-debt report with identifier suggestions as diffs (`accessibilityIdentifier`
on iOS, `testTag` or `android:id` on Android), the test-bypass suggestion, and regression culprit analysis from git
history.

## Later

Web apps, physical iOS devices (driver already XCUITest-based), parallel devices, shared run
history (commercial candidate), embedded simulator mirror, PR bot, `MessagesAPIBackend`.
