# 09 — macOS app

## Principles
- A thin SwiftUI front-end over the `Engine` actor (module `CrampetEngine`), linked in-process. If logic would be needed in CI, it belongs in the root package.
- Every screen is a projection of engine events. The app can quit and reopen a session from its event log.
- Swift 6 language mode, strict concurrency, `@Observable`, default MainActor isolation (app target only), SwiftUI only.

## Project settings (applied 2026-09-27)
| Setting | Now | Target | Why |
|---|---|---|---|
| `ENABLE_APP_SANDBOX` | ✅ NO | — | Must spawn `xcodebuild`, `xcrun simctl` and `claude`, and read arbitrary project folders. [ADR-0006](adr/0006-no-app-sandbox.md) |
| `SWIFT_VERSION` | ✅ 6.0 | — | Strict concurrency |
| `ENABLE_HARDENED_RUNTIME` | ✅ YES | — | Notarisation |
| `MACOSX_DEPLOYMENT_TARGET` | 27.0 | 27.0 (decision Q11) | |
| Location | ✅ `apps/macos/` | — | Links `CrampetEngine` + `CrampetPrimitives` from the root package (local package reference `../..`) |

## Structure
```
apps/macos/
  Crampet.xcodeproj
  Crampet/
    CrampetApp.swift          composition root: builds the Engine (default EngineConfiguration: store path, process env; D44)
    Features/
      Projects/               welcome, recent projects, open (NSOpenPanel), detection summary, init wizard, doctor
      Author/                 intent → plan → live timeline → review → synthesis diff → verification → save
      Flows/                  list, detail (structured + YAML), selector grade badges, export
      Runs/                   configure, live progress, results, artifacts, JUnit
      Heal/                   inbox, proposal detail (diff, before/after, video, rationale, cost)
      Settings/               Claude login or API key, default device, budgets, claude path, logs
    Shared/                   timeline view, screenshot strip, YAML diff view, video player (AVKit)
```
Each feature has a `@Observable` model that subscribes to `engine.events(session)` and reduces events into view
state. Reducers are pure functions and unit-tested.

## Screens (v1)
1. **Projects.** Recent list, "Open project…", detection result (kind, evidence, schemes, bundle id), and an init
   wizard that writes `crampet.yaml`. Doctor panel with fix hints (install Claude Code, sign in to Claude or set an API key, Xcode version).
2. **Author.**
   - Intent prompt + environment picker → editable plan checklist.
   - Live timeline: per-action screenshot thumbnails, agent narration, current step, with Simulator.app alongside.
   - Questions appear inline.
   - Review: video + steps → Approve / Reject with feedback.
   - Synthesis diff → verification progress → Save.
3. **Flows.** Tags, last result, selector-grade badge, structured editor + raw YAML, Maestro export.
4. **Runs.** Selection (flows/tags/env/heal mode), live progress, per-step results with evidence, artifacts.
5. **Heal inbox.** Triage class + rationale, YAML diff, before/after screenshots, video, verification results,
   cost → Accept / Reject.
6. **Settings.** Claude: "Sign in with Claude" (opens Terminal running `claude auth login` with Crampet's
   `CLAUDE_CONFIG_DIR`, then shows `claude auth status`) or an Anthropic API key (Keychain)
   ([ADR-0012](adr/0012-claude-login-in-crampets-config-dir.md)); `claude` binary path override, default device, budgets.

## Live device view
v1: rely on Simulator.app next to Crampet (offer to arrange windows), plus per-action screenshots in the timeline.
Later: an embedded mirror via ScreenCaptureKit (needs Screen Recording permission).

## Distribution (open source, MIT)
- GitHub releases: a Developer ID-signed, notarised `.app` (zip/dmg).
- Homebrew cask for the app and a formula for the CLI.
- Sparkle for updates (later).
- The iOS driver sources ship inside the app bundle (`Contents/Resources/driver/`) and are built on first use per
  Crampet version and Xcode build (D55). The app carries its own `crampet` (`Contents/Helpers/`) with an "Install
  command-line tool" item that symlinks it; the cask can expose the same binary. The layout packages follow is in
  [05 Where the driver's sources are](device-layer/ios.md#where-the-drivers-sources-are).
