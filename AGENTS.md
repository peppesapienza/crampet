# AGENTS.md — Crampet

Guidance for coding agents (Claude Code, Codex, etc.) and humans working in this repo.
Read this first, then the doc(s) in `docs/` relevant to your task.

## What Crampet is

An open-source (MIT) macOS app + CLI, written entirely in Swift, that turns natural-language descriptions of
user journeys into **deterministic, self-healing e2e tests** for mobile apps. Native iOS first; Android later.

Loop: *describe → an AI agent explores the app on a simulator → a human approves the recording → Crampet
synthesises a deterministic flow file → flows run without AI → on failure an agent triages and proposes a
verified fix → a human accepts it*.
Phase 2: the agent also reads the app's codebase and proposes source changes (e.g. accessibility identifiers).

Full vision: [docs/01-vision.md](docs/01-vision.md).

## Current state (update this section as it changes)

- **Phase: M1 in progress (M0 done 2026-10-05; M2 started 2026-10-17; M3 started 2026-10-19, App-0 done 2026-10-20).** Spikes S0–S5 are complete ([docs/10-roadmap.md](docs/10-roadmap.md),
  findings in [docs/spikes/](docs/spikes/)); ADR-0002 (own driver) and ADR-0007 (Claude Code) are a go.
  Everything builds. Real code: `Primitives`, `Processes`, `HTTP`, `Driver`, `Device`, `DeviceIOS`, `AgentTools`,
  `Agents`, `YAML`, `Flows`, `Execution` (`SelectorMatcher`, `Runner`), `Authoring` (the session's state machine and
  plan), `Persistence` (`ProjectFolder`, `FlowFiles`, the
  `crampet.sqlite` index, session folders with run evidence and the NDJSON event log), `Projects` (`ProjectConfig`,
  environments, `ProjectInspector`) and `Secrets` (env vars and the gitignored `.crampet/env/<name>.env`); `Engine`
  has the project, environment, build and run-session use cases and `doctor` so far, and `Healing` is still an empty
  shell.
  - M1 started 2026-10-05: `Flows` reads flow files strictly and writes them canonically (the M1 core of the format,
    D13–D17); `Role`, `Permission`, `Platform` and `FlowID` are in `Primitives` (D18). The fixture's hand-written
    flows (`fixtures/sample-ios-app/.crampet/flows/`, #20) use every M1 action, starting with spike S5's journey
    (`auth/sign-in-open-settings.flow.yaml`); `FixtureFlowsE2ETests` runs each once on a simulator.
  - `Projects` reads and writes `crampet.yaml` (`ProjectConfig`, #5) through the shared `YAML` module (ADR-0013);
    `Engine` maps it to the runner's inputs. The fixture has one: `fixtures/sample-ios-app/.crampet/crampet.yaml`.
  - `Engine` is built from an `EngineConfiguration` (store folder, process env; D44). It has the project use cases
    (`openProject`, `initProject`, `inspect`, `flows`, `flow`), which take the opened `Project`, one checkout (D45),
    and an environment's variables and secrets; the CLI has `crampet env import|list` (#79, #6, #12). `SessionEvent`
    is what a session's `events.ndjson` holds (D46).
  - Run sessions (#13, D51): `Engine.startRun(project, RunRequest)` builds the app and the driver, boots and pins the
    simulator, runs each flow with `Runner`, and logs, indexes and keeps the evidence of each; `events` replays the
    log then follows it, and `cancel` stops the driver. `EngineRunE2ETests` runs the fixture's flows through it.
    `crampet run` (#18) runs a selection of flows (`--flow`, `--tag`) through it, prints each event and a summary,
    and exits by the run's `RunOutcome` (0 passed, 1 failed, 2 error, 130 cancelled).
    `RunProgress` is the one fold of a run's events, which `crampet run` prints and the app shows;
    `Engine.recordedEvents(inSession:)` reads a session from its folder.
  - `crampet doctor` (#15): `Engine.doctor()` checks Xcode, simulators, the driver's sources and build, `claude` and
    the agents' sign-in (a real request); only failures runs need exit 2.
  - Where the driver is (#14, D55, closing O1): `DriverBuild.locateSources()` takes `CRAMPET_DRIVER_SOURCES`, then
    `../share/crampet/driver` or `../Resources/driver` next to the executable, then the checkout; builds from sources
    are cached per `Crampet.version` (Primitives), Xcode build and a hash of everything the build reads, and use only
    the driver project's package pins (#157). Amended 2026-10-19 (#138): the install candidates
    hold the built products (`DriverProducts`), used with no build, which `scripts/build-driver-products.sh` makes;
    `doctor` warns when the selected Xcode didn't build them. Whether they run under another Xcode is #145.
  - Frames for the app's mirror (#141, D62): CrampetDriver serves `POST /v1/screen/frame`, one JPEG captured off the
    main thread, the first `DriverRawCommand` (a raw body, not JSON); `capture: mainActor` is the fallback. The
    host's `ScreenFrames` (#142) is an `AsyncSequence` in `Device` over any `UIDriver`, with two requests in flight;
    the app follows a session's device with `Engine.screenFrames(of:)`.
  - `ProjectInspector` (#7) tells a project's kind from its files and, for a native iOS app, its schemes and bundle ids
    through the `XcodeProjectReader` port (`XcodebuildProjectReader` in `DeviceIOS`); other stacks are `unsupported`.
  - `Device` has element fingerprints (`ElementFingerprint`, #4, D33); `Primitives` has the one secret redactor
    (`SecretRedaction`, #96, boundary 7).
  - Repo hygiene: CI (`ci.yml`, run by hand for now: the macOS runner credits ran out) and commit checks
    (`commits.yml`, the `commit-msg` hook) are in place (#1, #81, #82); making them required checks on `main` is the
    owner's repo setting (rest of #82).
  - The `BuildStrategy` port (#8) builds a target: `XcodeBuildStrategy` in `DeviceIOS` runs Xcode's incremental build
    in a DerivedData kept per checkout, with no cache of its own; a build's fingerprint is a hash of the app (D47).
    `Engine.build(_:platform:force:)` and `crampet build` expose it (#17).
  - `crampet inspect` prints a folder's `ProjectDescriptor`; `crampet init` writes `.crampet/` with a new id, the
    inspected app and the pinned device, model and runtime (#16, D49). Engine reaches its adapters through
    `Engine.Adapters` (internal: tests pass fakes).
  - M2 started 2026-10-17: `Authoring` has the session's state machine (`AuthoringSession`, D50), the `Plan` and
    its review (D52), and the `Planner` and `Explorer` ports (#31).
  - `Flows` has `FlowPatch` (#22), an RFC 6902 JSON Patch over the flow file's data with steps addressed by id,
    applied all-or-none and then read as strictly as a file (through the `YAML` module's `YAMLValue`); `FlowDiff`
    shows it as a unified diff of canonical texts.
  - Modules restructured into DDD bounded contexts on 2026-09-27 ([ADR-0010](docs/adr/0010-ddd-bounded-contexts.md)).
  - Repo layout (ADR-0015, #159, 2026-10-21): libraries in `packages/` (`core`, every module; `ui`, the Mac UI),
    products in `apps/` (`macos`: `CrampetMac.xcodeproj` building Crampet.app; `cli`: the `crampet` package), each
    building on its own; `Crampet.xcworkspace` opens them all. The CLI uses core's products only:
    `RunHandle.folder` is Engine's `SessionFiles`, so nothing outside core imports Persistence.
  - `apps/macos`: linked to the package; sandbox off; Swift 6. Its design was agreed on 2026-10-19 (D56–D62,
    [ADR-0014](docs/adr/0014-macos-ui-package.md), [09-macos-app](docs/09-macos-app.md)): native chrome over flat
    dark-first content, a local UI package (`CrampetUI`), one window per checkout, screens that replay event
    logs, a live device mirror streamed by the driver and session replay.
  - App-0 (#39): the UI package (`packages/ui`, `CrampetUI`) holds the design system (tokens with dark and
    light values, button and field styles, badges, a gallery), the Workspace seam (`SessionEvents`, `SessionReplay`,
    `RunViewState` and its reducer tests over recorded logs in `packages/ui/Fixtures/sessions/`) and the shell (one
    window per checkout, Welcome, Settings with the appearance, sidebar, inspector, commands). Debug ▸ Open Session
    Log… reopens a session from its event log. The screens are next (#40–#44); listing past sessions is #150.
  - Settings (#44): agents authenticate with `ANTHROPIC_API_KEY`, else an API key in the Keychain
    (`KeychainAPIKeyStore`, saved from the app's Settings), else the Claude login in Crampet's config directory
    (ADR-0012). `Engine.agentSignIn`, `saveAPIKey`, `removeAPIKey`, `setClaudePath`, `signInWithClaude`,
    `signOutOfClaude` and `testAgentSignIn` are what the screen calls; the `claude` path lives in `settings.json` in
    the store (`MachineSettings`). The default device and budgets are not there yet (D38 puts budgets in `crampet.yaml`).
  - `drivers/ios`: the working CrampetDriver (UI-test bundle). `fixtures/sample-ios-app`: complete for M0, including
    an in-app alert ("Delete card?").
- Owner decisions are recorded in [docs/11-decisions.md](docs/11-decisions.md). Don't reopen them without asking.
- Next step: the rest of milestone **M1**. Work is tracked as GitHub issues, not in the docs: pick from the
  [M1 milestone](https://github.com/peppesapienza/crampet/milestone/1) or the "Ready" column of the
  [project board](https://github.com/users/peppesapienza/projects/3) (`gh issue list --milestone "M1 — Core skeleton, deterministic runner, CLI"`).
  Exit: hand-written fixture flows run green 20/20 from the CLI. Open for M1: commit checks as required checks
  (#82) and the exit check (#21). M3's screens (#40–#44) can go alongside.
- Tracking: reference the issue in commits and PRs (`Closes #N`) and move it across the board. New work gets an
  issue (with a milestone and `area:` label), not a checklist item in `docs/`. Design changes still go in the docs
  and ADRs.

## Architecture in one paragraph

Everything is Swift. The root SwiftPM package (`Crampet`) holds **all** behaviour, split into DDD bounded contexts:
a shared primitives, pure domain contexts (`Flows`, `Execution`, `Authoring`, `Healing`, `Projects`, `Device`), adapters
that implement the contexts' ports (`DeviceIOS`, `Agents`, `AgentTools`, `Persistence`, `Secrets`), and an application
layer (`Engine`) that composes them. The SwiftUI app and the `crampet` CLI both link `Engine` in-process, so the CLI
does everything the app does (needed for CI).
Two child processes do the heavy lifting:
- **CrampetDriver**, our own XCUITest runner, serves a small HTTP API from inside the simulator.
- **Claude Code** (`claude --bare -p`, authenticated with an API key) runs the agents. It reaches the device
  only through Crampet's MCP tool endpoint, which is served in-process.

Deterministic runs never touch an LLM.
Details: [docs/02-architecture.md](docs/02-architecture.md).

## Target repo layout

Everything below exists, except `drivers/android/` and `apps/ios/`, which are created when work starts. Paths in the
docs written as `Sources/<Module>` or `Tests/<Module>Tests` are under `packages/core/`.

```
Crampet.xcworkspace              opens everything in Xcode: core, ui, the Mac app, the CLI, the driver, the sample app
packages/core/                   SwiftPM package `Crampet` (ADR-0015): every module below; Package.swift, Sources/, Tests/
  Sources/                       one folder per module; module name = `Crampet` + folder (Flows/ → CrampetFlows)
  # shared primitives
  Primitives/                  typed IDs, CrampetError, Platform, ArtifactRef, Cost, geometry (Point/Size/Rect)
  YAML/                        strict reading + canonical writing of Crampet's YAML files (ADR-0013); only Yams user
  # infrastructure (ADR-0011)
  Processes/                   child processes: ProcessRunner, signals, timeouts, line-streamed output
  HTTP/                        loopback HTTP/1.1 server on SwiftNIO (driver API + MCP endpoint)
  # core domain (pure, Linux-buildable)
  Flows/                         Flow aggregate, selectors + grades, FlowPatch, YAML codec, Maestro export
  Execution/                     Run aggregate, deterministic Runner, SelectorMatcher, divergences
  Authoring/                     authoring session, plan, deterministic synthesis; agent ports
  Healing/                       heal proposals, triage, heal policy, patch invariants; agent ports
  # supporting domain (pure, Linux-buildable)
  Projects/                      Project, descriptor, config, inspector; BuildStrategy, SecretProvider, XcodeProjectReader ports
  Device/                        ElementNode, Snapshot, InteractionTrace; DeviceLifecycle + UIDriver ports, DeviceSession
  # published language
  Driver/                        driver HTTP API, shared by host and on-device driver (one module, two folders):
    API/                         Codable wire types: commands, payloads, envelope (published language)
    Server/                      DriverRouter served through HTTP, linked by drivers/ios
  # adapters
  DeviceIOS/                     simctl lifecycle, Xcode tools, XCUITest driver client, driver build/launch/supervision
  Agents/                        ClaudeCodeCLI, role implementations of agent ports, prompts
  AgentTools/                    MCP device tool server, guards, InteractionTrace recording
  Persistence/                   GRDB repositories, artifact store, NDJSON event logs
  Secrets/                       env vars, then the gitignored .crampet/env/<name>.env: SecretProvider, ${vars} (D39, D40)
  # application layer
  Engine/                        use cases, sessions, orchestration, policies, budgets; `Engine` façade actor
  Tests/                         Tests/<Folder>Tests (target Crampet<Folder>Tests); E2E gated by CRAMPET_E2E=1
                                 fakes shared by test targets: Tests/<Folder>TestSupport (target Crampet<Folder>TestSupport)
packages/ui/                     SwiftPM package `CrampetUI`: DesignSystem, Workspace, Features, Tests/, Fixtures/sessions/
                                 (the Mac app's UI: ADR-0014)
apps/macos/                      CrampetMac.xcodeproj (target and scheme CrampetMac, product Crampet.app) + CrampetMac/
                                 (the composition root)
apps/cli/                        SwiftPM package `CrampetCLI`: the `crampet` executable (swift-argument-parser) + its tests
drivers/ios/                     CrampetDriver.xcodeproj — host app + UI-test bundle with HTTP server
drivers/android/                 (future) Kotlin instrumentation driver, same HTTP API
spikes/                          throwaway M0 spike code (findings go to docs/spikes/)
fixtures/sample-ios-app/         SwiftUI fixture app for spikes, contract tests and evals
docs/                            design docs + ADRs (docs/adr/)
```

## Hard boundaries (do not violate without a new ADR)

1. **The app and CLI contain no business logic.** They call the `Engine` actor (module `CrampetEngine`). If it would be needed in CI, it goes in `packages/core`.
2. **Only `DeviceIOS` knows about simctl, xcodebuild-for-driver or the driver's HTTP API** on the host side (`Driver`
   holds the shared wire types and the server that runs inside the driver). Everything else uses the `Device` context: its ports (`DeviceLifecycle`, `UIDriver`), `DeviceSession` and the platform-neutral `ElementNode` model.
3. **Only `Agents` spawns `claude` or talks to an LLM.** Authoring and Healing define the agent ports (`Planner`, `Explorer`, `SynthesisReviewer`; `Triager`, `Healer`); `Agents` implements them behind `AgentBackend`. `Engine` passes the `AgentTools` endpoint (URL + token) to `Agents`, which never imports `AgentTools`.
4. **No LLM call is ever on the deterministic run path.** `crampet run --heal off` must work with no API key.
5. **Healing never silently rewrites a flow.** It produces a `HealProposal` (patch + evidence + verification runs), and applying it is a separate, policy-gated action. See [ADR-0005](docs/adr/0005-healing-produces-proposals.md).
6. **Heals must not weaken assertions.** A heal cannot remove or loosen steps marked `locked` or assertion steps; such cases are escalated as suspected regressions.
7. **Secrets never enter model context.** Agents use `fill_secret(ref, name)`; the tool layer resolves the value and event logs redact it.
8. **Agents only touch the device through Crampet's MCP tools.** Claude Code's built-in tools are denied for device roles. Only the phase-2 code role gets file tools, and only inside a git worktree.
9. **The host decides *which* element; the driver re-finds it by identity and acts on it in the same request.**
   - Selector matching lives in `SelectorMatcher` in the `Execution` context (an `ElementSelector` from Flows × a `Snapshot` from Device → `ElementNode`). `Device` knows only elements and exact-match `ElementQuery`s, never selectors.
   - Actions send an exact-match `ElementQuery` with at least one identity key (identifier, label or text); type and index only narrow. Never send coordinates from an earlier snapshot.
   - The driver refuses (`TARGET_NOT_FOUND`/`AMBIGUOUS`/`MOVED`) rather than guessing.
   - See [05-device-layer §1.1](docs/device-layer/interfaces.md#11-how-an-action-reaches-an-element).
10. **Keep non-Apple-specific modules Linux-buildable** (no AppKit/Security/XCTest imports in `Primitives`, `YAML`, `Driver`, the domain contexts `Flows`, `Execution`, `Authoring`, `Healing`, `Projects`, `Device`, or `Engine` core types). Platform code lives in adapters. `Processes` and `HTTP` are infrastructure: only adapters and `Driver/Server` import them, never domain contexts ([ADR-0011](docs/adr/0011-shared-processes-and-http-modules.md)).
11. **Dependency rule: `Primitives` ← domain contexts ← adapters ← `Engine` ← app & CLI.**
    - Domain contexts never import adapters or third-party SDKs. The one exception is the `YAML` module (Yams), imported by `Flows` and `Projects` because the flow file and `crampet.yaml` are those contexts' published languages ([ADR-0013](docs/adr/0013-shared-yaml-module.md)).
    - Ports (repositories, `BuildStrategy`, `SecretProvider`, device and agent ports) are owned by the context that needs them. Adapters implement them; `Engine` wires them together.
    - See [ADR-0010](docs/adr/0010-ddd-bounded-contexts.md) and [02-architecture §2.1](docs/02-architecture.md#21-context-map--dependency-rule).

## Conventions

- Commits: [Conventional Commits](https://www.conventionalcommits.org/en/v1.0.0/), `type(scope)!: subject`.
  - Types: `feat`, `fix`, `docs`, `style`, `refactor`, `perf`, `test`, `build`, `ci`, `chore`, `revert`.
  - Scope is optional and lowercase; use the module folder (`flows`, `execution`, `device-ios`, `engine`, `cli`) or `app`, `driver`, `fixture`, `docs`.
    `!` marks a breaking change.
  - Every commit links a GitHub issue on its own line in the body or footer: `Closes #N` when it finishes the issue,
    `Refs #N` when it's a step towards it (`Fixes` and `Resolves` also work). No issue yet? Create one first (milestone and `area:` label).
    A reference in the subject (`(#3)`) doesn't count. Merge and revert messages are exempt.
  - GitHub PRs are rebase-merged, so every commit lands on `main` as written: squash `fixup!`/`wip` commits (`git rebase -i --autosquash`) before merging.
  - `.githooks/commit-msg` enforces this through `scripts/check-commit-message.sh`. Enable it once per clone with
    `git config core.hooksPath .githooks` (a worktree shares the clone's config).
  - CI (`.github/workflows/commits.yml`, manual for now) runs `scripts/check-commit-range.sh --check-issues` over the PR's
    commits. It also checks that the linked issues exist and rejects leftover `fixup!` commits. Run it locally with
    `scripts/check-commit-range.sh origin/main`.
- Formatting: `swift format` (bundled with the toolchain) using the repo's `.swift-format`: 2-space indent, 100 columns.
  Run `swift format -i -r <paths>` before committing; `swift format lint -r --strict` must pass.
- Comments say *why*, not *what*: a constraint, a measured fact, a decision (`D21`, `ADR-0013`), a gotcha or an
  invariant the code can't show. Don't write one that restates a name or signature (`/// The app's tree.` on
  `app`), narrates the next line, or repeats a doc in `docs/`: link it instead. Keep doc comments short, one to
  three lines; reach for a bulleted block only for a spec the types can't carry (`AgentView`'s pruning rules).
  Document `Throws` and parameters only when they add something. When you touch a comment, tighten it. No
  Xcode file headers (`//  Foo.swift  Created by …`).
- Long strings (messages, hints, help text) are one `"""` literal with a trailing `\` on each continued line, not
  literals joined with `+`; `+` is for adding a value that isn't a literal.
- Swift 6 language mode, strict concurrency. The app uses `@Observable` with default MainActor isolation; library code is `Sendable`, actor-isolated where stateful, and never MainActor by default (the one exception is
  `DriverRouter`, whose handlers drive XCTest on the main thread).
- `let` by default; `var` only when mutation is actually needed. Wire types and other value types use `public let`;
  types with builder-style modifiers (copy-and-modify, e.g. `ElementQuery`) use `public private(set) var`.
- Prefer static types; erase on purpose. Parameters and opaque returns use `some P`. Use `any P` only at real
  erasure points: heterogeneous collections, values chosen at runtime (e.g. `Engine` holding `any DeviceLifecycle`),
  returns whose concrete type varies, signatures the standard library fixes (`any Error`, `any Decoder`), and stored
  dependencies that are injected.
  - A stored dependency that's faked in tests or differs per platform (a process runner, a `UIDriver`) is taken as
    `some P` and stored as `any P`, defaulting to the real one where the module has it:
    `init(runner: some ProcessRunning = ProcessRunner())` with `let runner: any ProcessRunning` (see
    `SimctlLifecycle`, `DeviceSession`).
  - Don't make the type generic over it. The parameter would spread into every annotation, need a constrained
    extension for the default init, and make nested types per-instantiation (`DriverBuild<ProcessRunner>.Product`).
    Make a type generic only when its callers use the concrete type.
- Behaviour lives on the type it's about: prefer methods, computed properties, conversion initializers
  (`DeviceInfo.State(simctl:)`), `description` and extensions (including on collections, `extension [DeviceInfo]`) over
  static or free helpers that take the value as their first argument. Adapter-specific extensions on domain or
  Foundation types stay `fileprivate`/`internal` in the adapter; avoid names that shadow standard-library members.
- Nest a type in the one it belongs to when it only makes sense with it (`ClaudeCodeCLI.Turn`,
  `ClaudeCodeEvent.Session`, `SimctlLifecycle.VideoRecording`); keep top-level what several types share (`ClaudeModel`,
  `JSONValue`). Don't name a nested type `Result`: it hides `Swift.Result` in that scope. A type's extensions and
  nested types that need their own file go in `Owner+Topic.swift` (`ClaudeCodeCLI+Turn.swift`).
- Values from outside Crampet whose set can grow (a CLI's statuses, the driver's element types) are
  `RawRepresentable` structs with `static let` constants, not enums, so a new value still decodes (`ElementType`,
  `ClaudeCodeResult.Subtype`). Closed enums are for sets Crampet owns (`Role`, `CrampetError.Code`). The standard
  library already encodes a `String` `RawRepresentable` as a plain string: don't write `init(from:)`/`encode(to:)`.
- Decode external formats tolerantly and in one pass. Their wire shapes stay private to the decoding file
  (`ClaudeCodeEvent+Decoding.swift`), apart from the public model; a missing required field drops the item rather
  than defaulting it to `""`.
- A type that holds a secret (an API key, a bearer token) implements `description`, `debugDescription` and
  `customMirror` without it, so printing, `dump` and test failures can't leak it (`DriverClient`, `ToolEndpoint`,
  `ClaudeCodeCLI.Configuration.Authentication`). Secrets never enter model context either (boundary 7).
- An unstructured `Task {}` needs a comment saying why structured concurrency doesn't fit (e.g. reading has to
  outlive the caller's cancellation). Stop child processes with `RunningProcess.stopEscalating`, not by hand.
- Dependencies are deliberately few: swift-argument-parser, Yams (`YAML` only), GRDB, the official MCP Swift SDK, swift-subprocess (`Processes` only), SwiftNIO (`HTTP` only). Any new dependency needs a line in the relevant ADR.
- Module naming ([ADR-0010](docs/adr/0010-ddd-bounded-contexts.md)):
  - The module name is always `Crampet` + folder name, set with `path:` in `Package.swift` (`Sources/Flows` → `import CrampetFlows`). The prefix keeps module names from colliding with SDK or Apple modules. In prose, refer to a module by its folder name.
  - Folders for contexts use plural or activity names (`Flows`, `Projects`, `Execution`); types inside use domain nouns (`Flow`, `Project`, `Run`). Name the domain concept, not the technology (`AgentTools`, not `MCP`).
  - Never name a type the same as its module (Swift qualified lookup breaks). Hence the façade actor is `Engine`, in module `CrampetEngine`.
- Errors: `CrampetError { code, message, hint? }` (Primitives) with a closed `code` enum. Adapters turn errors from
  below (Foundation, a child process, a decoder) into `CrampetError`s with their context's code, except
  `CancellationError`, which passes through: call `try Task.checkCancellation()` before wrapping.
- Events: every long-running session (authoring, run, heal) writes an append-only NDJSON event log. UI state is a projection of it.
- Tests: Swift Testing (`@Test`) for unit tests. Driver and E2E tests run on a simulator against `fixtures/sample-ios-app` behind `CRAMPET_E2E=1`.
  One simulator runs one XCUITest session at a time: parallel E2E runs (two worktrees, two agents) each pass their
  own simulator's UDID in `CRAMPET_E2E_DEVICE_ID` (default: an "iPhone 17"; `packages/core/Tests/DeviceIOSTests/Support/E2E.swift`).
  Nest every simulator suite in the serialized `E2E` suite (`extension E2E { @Suite struct … }`): Swift Testing runs
  suites in parallel otherwise.
- When you change a boundary, an interface, or the flow format, update the matching doc in `docs/`. New architectural decisions get an ADR (template in `docs/adr/README.md`).

## Commands

```bash
swift build --package-path packages/core          # every module
swift test --package-path packages/core           # unit tests (Swift Testing)
swift test --package-path packages/ui             # the Mac app's reducers over recorded logs
swift test --package-path apps/cli                # the CLI's parsing, report and exit codes
scripts/crampet --help                            # the CLI from its sources (swift run in apps/cli)

# macOS app (links packages/core and packages/ui; builds Crampet.app)
xcodebuild -project apps/macos/CrampetMac.xcodeproj -scheme CrampetMac -destination 'platform=macOS' build

# everything in one Xcode window, one DerivedData (each project above still builds on its own). Schemes:
# `CrampetMac` is the app and `crampet` the CLI; `CrampetDriver` is listed twice, core's Driver module and the
# driver's project
open Crampet.xcworkspace
xcodebuild -workspace Crampet.xcworkspace -scheme CrampetMac -destination 'platform=macOS' build

# iOS driver (UI-test bundle) and fixture app
xcodebuild -project drivers/ios/CrampetDriver.xcodeproj -scheme CrampetDriver -destination 'generic/platform=iOS Simulator' build-for-testing
xcodebuild -project fixtures/sample-ios-app/SampleApp.xcodeproj -scheme SampleApp -destination 'generic/platform=iOS Simulator' build

# once per clone: enforce conventional commit messages
git config core.hooksPath .githooks

# formatting
swift format -i -r packages/core/Package.swift packages/core/Sources packages/core/Tests packages/ui/Package.swift packages/ui/Sources packages/ui/Tests apps/cli/Package.swift apps/cli/Sources apps/cli/Tests apps/macos/CrampetMac drivers/ios fixtures/sample-ios-app
swift format lint -r --strict packages/core/Package.swift packages/core/Sources packages/core/Tests packages/ui/Package.swift packages/ui/Sources packages/ui/Tests apps/cli/Package.swift apps/cli/Sources apps/cli/Tests apps/macos/CrampetMac drivers/ios fixtures/sample-ios-app
```

Add `CODE_SIGNING_ALLOWED=NO` to xcodebuild commands when there's no signing identity (e.g. CI).

CI (`.github/workflows/ci.yml`, triggered by hand while the `xcode-27` runner's credits are out; its PR and `main` triggers
are commented in place, and skip docs-only changes) runs the macOS commands above on that runner. E2E tests and the Linux checks below are not run in CI. A second workflow, `commits.yml`, checks
commit messages (also manual for now; run `scripts/check-commit-range.sh --check-issues origin/main` locally).

Boundary 10 (Linux-buildable modules) is enforced by two scripts you run yourself before touching a domain module's imports
or dependencies:

```bash
scripts/check-linux-imports.sh      # allow-list of imports in the Linux-safe modules; runs anywhere
docker run --rm -v "$PWD":/src -w /src swift:6.4 scripts/build-linux-modules.sh   # builds them on Linux
```

The module list lives in `scripts/linux-modules.sh`; add a context there when it must stay Linux-buildable. The Linux build
needs Swift 6.4, like macOS; 6.2 doesn't compile `Driver`.

## Docs index

| Doc | Read when |
|---|---|
| [01-vision](docs/01-vision.md) | You need product context, goals/non-goals, glossary |
| [02-architecture](docs/02-architecture.md) | Any cross-module change |
| [03-domain-model](docs/03-domain-model.md) | Touching entities or state machines |
| [04-flow-format](docs/04-flow-format.md) | Touching flow files, runner, synthesiser, exporters |
| [05-device-layer](docs/05-device-layer.md) | Touching DevicePort, CrampetDriver, simctl, Android plans |
| [06-agents](docs/06-agents.md) | Touching prompts, tools, Claude Code integration, budgets |
| [07-healing](docs/07-healing.md) | Touching triage/heal/proposal logic |
| [08-interfaces](docs/08-interfaces.md) | Touching driver HTTP API, MCP tools, engine API, CLI |
| [09-macos-app](docs/09-macos-app.md) | Touching the SwiftUI app |
| [10-roadmap](docs/10-roadmap.md) | Milestone goals and exit criteria (tasks live in [GitHub issues](https://github.com/users/peppesapienza/projects/3)) |
| [11-decisions](docs/11-decisions.md) | Before making a call that belongs to the owner |
| [12-references](docs/12-references.md) | External tools, prior art, verified facts |
| [adr/](docs/adr/README.md) | Why things are the way they are |

The big docs (02, 03, 04, 06, 08) open with a **Map** of their sections: read the section you need, not the whole file.
`05-device-layer` and `11-decisions` are indexes over `docs/device-layer/` and `docs/decisions/`: open the part you need. Look a decision up by ID (`grep -rn '^| D44 ' docs/decisions/`; the index is in [11-decisions](docs/11-decisions.md)). `docs/spikes/` is archive: don't read it for current behaviour.
