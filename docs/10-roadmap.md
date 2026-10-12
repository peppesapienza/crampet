# 10 — Roadmap

Each milestone ends with something runnable. The order retires the biggest risks first:
1. Can our own XCUITest driver give fast, faithful snapshots and reliable input on SwiftUI apps?
2. Can Claude Code, driving Crampet's MCP tools, author flows that synthesise into deterministic tests?
3. Can healing be precise?

The Mac UI comes after the engine is proven via the CLI.

## M0 — Spikes (throwaway code in `spikes/`, findings in `docs/spikes/NN-name.md`)
- [x] **S0 Fixture app.** Built out 2026-10-02; the custom in-app alert ("Delete card?" on the single-use card
  screen) followed on 2026-10-05, E2E-tested through the driver's `alert` command. A SwiftUI alert sits in the app's
  own tree, not on a system surface ([S1 findings](spikes/01-driver.md#in-app-alerts-2026-10-05)). Variants are a
  `-crampetVariant` launch argument rather than a build flag. Also: `-crampetSkipLogin`, `-crampetDisableAnimations`,
  a toast over "Done" and a Layout shift screen for the wrong-target tests. Scope:
  - login with a `-crampetTestMode` bypass, a tab bar, and a scrolling list;
  - a modal, a system permission prompt, and a custom alert;
  - text + secure fields, a web view, and one UIKit screen;
  - a build flag that produces "drift variants" (renamed ids, moved buttons, a new interstitial) and "bug variants".
- [x] **S1 Driver skeleton.** Done 2026-10-02 ([findings](spikes/01-driver.md)): all targets met except the 250 ms tap
  (~450–600 ms; XCTest's idle wait, accepted in D4); zero wrong-target taps; fallback rate 0%. ADR-0002: **go**
  (owner, 2026-10-05). Original scope: `drivers/ios/CrampetDriver.xcodeproj` exists, and its placeholder `testServe()` runs on the simulator. Link `CrampetDriver`, then build XCUITest `testServe()` with an `NWListener` HTTP server; `health`, `snapshot`, `act` (identity re-resolution + element API + resolved-frame fallback), `alert`.
  Measure:
  - cold start, snapshot latency and tap round-trip;
  - SwiftUI attribute fidelity (identifier/label/value/frames);
  - SpringBoard alert access, secure-field typing, and ways to disable animations;
  - element-API vs fallback latency and fallback rate, and wrong-target taps under an overlay and a layout shift (must be zero).
- [x] **S2 simctl lifecycle.** Launch with args/env, `privacy grant`, `status_bar override`, `io recordVideo` start/stop,
  log streaming, and crash report discovery. Done 2026-10-03 ([findings](spikes/02-simctl.md)): all on
  `SimctlLifecycle`, E2E-tested with the fixture's crash variant. Logs are read after the fact (`log show`), not
  streamed live.
- [x] **S3 Snapshot → agent view.** Normalise + render the compact tree. Measure tokens per screen for 5 fixture screens.
  Done 2026-10-03: 85–392 tokens per screen through Claude Code, 90–97% less than the raw JSON
  ([findings](spikes/03-agent-view.md)).
- [x] **S4 Claude Code integration.** Done 2026-10-03 ([findings](spikes/04-claude-code.md)); all nine scenarios pass:
  - `ClaudeCodeCLI` handles stream-json, cancellation and isolation.
  - The MCP endpoint is in-process: `AgentToolServer` on `CrampetHTTP`
    ([ADR-0011](adr/0011-shared-processes-and-http-modules.md)).
  - Auth is an API key or the user's own Claude login ([ADR-0012](adr/0012-claude-login-in-crampets-config-dir.md)).
  - `claude` connects with built-in tools off and the user's setup kept out.
  - `--json-schema`, `--resume`, SIGINT (stops in 0.9 s, cost still reported), `--max-turns` and `--max-budget-usd`
    behave as expected.
  - Roles use `--system-prompt` (replace).
- [x] **S5 End-to-end agent loop.** The Operator completes "log in and open Settings" on the fixture via MCP tools.
  Done 2026-10-04 ([findings](spikes/05-agent-loop.md)):
  - Built: `DeviceSession`, `XCUITestUIDriver` and `DeviceTools` (`observe`, `tap`, `fill`, `hide_keyboard`,
    `finish`), plus the Operator prompt.
  - 15/15 runs passed in the final configuration. Sonnet: 10 turns, ~$0.026, ~24 s, zero tool errors.
  - Sonnet becomes the default model (D8). Refs stay stable for unchanged elements (D10), and device calls queue
    (D11).

Exit: go/no-go on ADR-0002 (driver), ADR-0007 (Claude Code backend) and the MCP transport; record numbers in the spike docs.
- ADR-0007: **go** (S4 + S5).
- MCP transport: **in-process HTTP** (O2 closed in S4).
- ADR-0002: **go** (owner, 2026-10-05; S1 + S5).

**M0 is complete (2026-10-05).**

## M1 — Core skeleton, driver, deterministic runner, CLI
- Repo hygiene: `CONTRIBUTING.md`, GitHub Actions (macOS: build, unit tests, `swift format lint`; Linux: build of Linux-safe modules).
- ✅ Done 2026-09-27 (bootstrap):
  - root `Package.swift` with all modules; `apps/macos` linked as a local package with the sandbox off and Swift 6;
  - shared schemes;
  - `.swift-format`, `LICENSE` (MIT), `README.md`, `.gitignore`;
  - skeleton `drivers/ios` and `fixtures/sample-ios-app` projects.
- `Primitives` (typed IDs, `Platform`, `ArtifactRef`, `Cost`), `Flows` (schema, Yams codec, canonical writer, validation,
  JSON Patch), `Driver`.
  - ✅ 2026-10-05: `Flows` reads the M1 core of the format strictly (D13–D17) and writes it canonically, with
    `ElementSelector` grades and `Template` variables; `FlowID`, `Platform`, `Role` and `Permission`
    in `Primitives` (D18). Still to come: `FlowPatch` (JSON Patch, for M2/M4) and the `FlowRepository` port.
- `Device` (ElementNode, Snapshot and the agent view since S3; `ElementQuery`, `UIDriver` and `DeviceSession` with refs,
  waits and the effect check since S5; the rest of `UIDriver` (health, app state, swipe, alerts, buttons) since
  2026-10-05; `waitUntil` and `scroll` since 2026-10-08: still to add fingerprints) and
  `DeviceIOS` (`SimctlLifecycle`, driver build/cache/launch/supervision, `DriverClient`, `XCUITestUIDriver`).
- `Projects`: inspector (iOS native + detection of the other kinds as unsupported); `XcodeBuildStrategy` adapter, build cache.
- `Execution` (`Runner`, `SelectorMatcher`, waits), `Persistence` (including flow snapshots, D23), `Secrets`, `Engine` (run sessions only).
  - ✅ 2026-10-08: `SelectorMatcher` (D16 normalisation, D21 twins, D24 relations, fallbacks with drift source).
  - ✅ 2026-10-12: `Runner` for the M1 actions (D25–D27): waits, interruptions, refusal retries, `runFlow`,
    evidence with secrets redacted. The fixture's flow passes on a simulator (`RunnerE2ETests`).
  - ✅ 2026-10-12: system prompts prevented per flow (D28) and the device language pinned (D29); `crampet.yaml`
    `device.locale` and `crampet run --locale` come with `Projects` and the CLI.
- CLI: `doctor | init | inspect | build | run` (+ JUnit).
- Exit: hand-written flows for the fixture run green 20/20 from the CLI.

## M2 — Authoring (engine + CLI)
- `AgentTools` (the remaining tools, guards, trace; `observe`/`tap`/`fill`/`hide_keyboard`/`finish` exist since S5),
  `Agents` (`ClaudeCodeCLI` and the Operator prompt exist since S4/S5; Planner, Explorer/Operator role implementations), `Authoring` (deterministic synthesis + Synthesiser pass, verification loop).
- `crampet author "<intent>"` interactive in the terminal.
- Eval harness v1 (authoring success, determinism, cost).
- Exit: 5 intents on the fixture → golden flows that pass verification without manual edits.

## M3 — Mac app v1
- Projects, Author, Flows, Runs, Settings (Keychain API key).
- Exit: author and run a flow on a real (non-fixture) iOS project end-to-end from the app.

## M4 — Healing
- Divergence handoff, deterministic checks, Triage, Healer, invariants, verification, proposals, Heal inbox, policy.
- Eval with drift and bug variants.
- Exit: drift heal precision ≥ 90%, and **zero** passing patches on bug variants.

## M5 — CI & distribution
- `crampet run --ci`, artifacts layout, `heal-summary.md`, patch files, exit codes; a GitHub Actions example workflow.
- Maestro exporter.
- Notarised releases, Homebrew cask + formula, `crampet mcp` stdio mode documented.

## M6 — Phase 2: code-aware
- Code surgeon in a git worktree: selector-debt report → identifier suggestions as diffs; test-bypass suggestion;
  regression culprit analysis from git history.

## M7 — Android
- `AdbLifecycle`, Kotlin driver implementing `/v1` (or UiAutomator2 adapter first), `GradleStrategy`, per-platform
  selector overrides, "re-synthesise intents for Android".

## Later
React Native (Metro awareness), physical iOS devices (driver already XCUITest-based), parallel devices, shared run
history (commercial candidate), embedded simulator mirror, PR bot, `MessagesAPIBackend`.
