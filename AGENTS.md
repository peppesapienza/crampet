# AGENTS.md — Crampet

Guidance for coding agents (Claude Code, Codex, etc.) and humans working in this repo.
Read this first, then the doc(s) in `docs/` relevant to your task.

## What Crampet is

An open-source (MIT) macOS app + CLI that turns natural-language descriptions of
user journeys into **deterministic, self-healing e2e tests** for mobile apps: iOS, Android and React Native. The
Swift build is iOS-only and macOS-only; the Rust rebuild runs on macOS, Linux and Windows (D73).

Loop: *describe → an AI agent explores the app on a simulator → a human approves the recording → Crampet
synthesises a deterministic flow file → flows run without AI → on failure an agent triages and proposes a
verified fix → a human accepts it*.
Phase 2: the agent also reads the app's codebase and proposes source changes (e.g. accessibility identifiers).

Full vision: [docs/01-vision.md](docs/01-vision.md).

## Rust rebuild (in progress, read before any change)

The owner decided on 2026-12-05 (D72, [ADR-0018](docs/adr/0018-rust-rebuild-with-gpui.md)) to rebuild everything
that runs on the host in **Rust**, with the app on **[GPUI](https://gpui.rs)** instead of SwiftUI. The plan, crate
map, conventions and parity checks are in [docs/13-rust-rebuild.md](docs/13-rust-rebuild.md); the milestones are in
[docs/10-roadmap.md](docs/10-roadmap.md).
- **Migrate first, then build (D74).** The Swift tree is frozen: no new features, only the fixes the migration
  needs. M4–M8 port what exists to Rust at parity (foundations, run path, authoring, GPUI app, cutover). New features
  start at M9 and land in Rust only. Don't add a feature to either tree during M4–M8.
- **Multi-platform from the start (D73).** The app, the CLI and the engine build and are tested on **macOS, Linux and
  Windows**. iOS targets need a macOS host; **Android** (M10, a Kotlin driver on the same `/v1` API) and **React
  Native** apps (M12, through the iOS and Android drivers) will work from any host. OS-specific code lives only in adapters
  behind `#[cfg(target_os = …)]`, never in domain crates. Use `Path`/`PathBuf` and `directories`, never POSIX
  string paths, and don't assume signals or `~/Library`.
- **Until the cutover (M8), the Swift tree is the reference.** The rest of this file describes it, and its
  boundaries and conventions still apply to Swift code. The Rust form of each convention is in
  [13 §5](docs/13-rust-rebuild.md#5-conventions-swift--rust).
- **What isn't Rust:** CrampetDriver (`drivers/ios`, Swift, because XCUITest needs it), `fixtures/sample-ios-app`
  (SwiftUI), and the Android driver (`drivers/android`, Kotlin).
- **What can't change:** the flow file, `crampet.yaml`, `.crampet/`, the sqlite schema, `events.ndjson`, the driver
  API `/v1`, the MCP tools and the CLI's surface. The port is checked against the existing fixtures and recorded
  sessions ([13 §2, §8](docs/13-rust-rebuild.md#2-what-must-not-change)).
- **Rust layout:** a Cargo workspace at the root, with one crate per bounded context in `crates/<folder>`, named
  `crampet-<folder>` (`crates/flows` → `crampet-flows`). The dependency rule and the hard boundaries below hold for
  crates as they do for modules.
- **Port, don't redesign.** A behaviour change the port uncovers gets its own issue. D79 says where the port may
  differ from Swift, and D78 how it handles the OSes' differences. The questions still open
  ([13 §10](docs/13-rust-rebuild.md#10-open-questions)) are owner calls: follow their working assumption and don't
  settle them yourself.
- Rust commands are under [Commands](#commands); `scripts/check.sh` runs them when the workspace, `contracts/` or the
  golden fixtures change.
- **Measure a port against the Swift baseline** in `contracts/baseline/`: map the Swift target's rows in
  `tests/<Target>.tsv` to the ported tests, and check the Rust CLI with `scripts/parity/compare.sh --cli
  target/debug/crampet` ([its README](contracts/baseline/README.md) is the reference).

## Current state (keep this short: history is in git, the issues and docs/decisions/)

- **Built:** every module; of `Healing` (M11), only the patch invariants (#49). `crampet` has `init`, `inspect`,
  `build`, `run`, `device`, `env`, `auth`, `doctor` and `author`, all through `Engine`. `Engine.startRun` builds the app and
  CrampetDriver, boots the project's simulator (creating it when none exists, D66) and runs flows with `Runner`,
  logging every event (`events.ndjson`, D46, D51).
- **M2:** `Engine.startAuthoring`/`reply` (#34) run a whole authoring session (Planner, Operator on the device tools,
  deterministic synthesis and the Synthesiser pass, one verification run, save), and `crampet author` (#35) drives it
  at a prompt, and the app's Author screen does the same. Not yet: N consecutive verification runs (#33).
- **Mac app (M3):** `packages/ui` holds the design system, the agent feed components, the Workspace seam (reducers
  over recorded logs) and the screens: Welcome/Projects, Flows, Runs with the Evidence tab and the live device
  mirror, and Agents, where agents sign in (ADR-0017) and each role picks its model, and Author (#41's first half:
  the session as an agent feed, from the plan's review to the save). Overview, Heal and Environments are placeholders.
- **Fixture:** `fixtures/sample-ios-app`, with hand-written flows in `.crampet/flows/` that use every M1 action; the
  E2E suites and the soak need `.crampet/env/local.env` in it.
- **CI:** `ci.yml` and `commits.yml` run by hand only (the macOS runner's credits ran out), so run the checks under
  Commands yourself before pushing. E2E and the Linux checks are never run in CI.
- **Rust rebuild:** in progress (D72–D76, ADR-0018); the Swift tree is frozen. `crates/` has the domain crates and the
  run-path and agent adapters, each checked against `contracts/baseline/`; the engine, CLI, agent tools and app are
  being ported. The plan and its open questions are in [docs/13-rust-rebuild.md](docs/13-rust-rebuild.md).
- **Android:** not started; it's M10, in Rust after the migration (D73, D74; #67); the seams and what's still iOS-only are in
  [docs/device-layer/android.md](docs/device-layer/android.md).
- Owner decisions are recorded in [docs/11-decisions.md](docs/11-decisions.md). Don't reopen them without asking.
- **Tracking:** work is GitHub issues, not checklists in `docs/`. What's in progress and what's next live only in the
  [milestones](https://github.com/peppesapienza/crampet/milestones) and the
  [project board](https://github.com/users/peppesapienza/projects/3) (pick from its "Ready" column); don't record
  them here. Exit criteria are in [docs/10-roadmap.md](docs/10-roadmap.md). Reference the issue in commits and PRs
  (`Closes #N`) and move it across the board; new work gets an issue with a milestone and an `area:` label. Design
  changes still go in the docs and ADRs. `.github/workflows/issue-triage.yml` labels `needs-triage` an issue that
  lacks either and comments once; the issue forms in `.github/ISSUE_TEMPLATE/` set the area.

## Architecture in one paragraph

Everything on the host is Swift today, and is being rebuilt in Rust (see above). The root SwiftPM package (`Crampet`) holds **all** behaviour, split into DDD bounded contexts:
a shared primitives, pure domain contexts (`Flows`, `Execution`, `Authoring`, `Healing`, `Projects`, `Device`), adapters
that implement the contexts' ports (`DeviceIOS`, `Agents`, `AgentTools`, `Persistence`, `Secrets`), and an application
layer (`Engine`) that composes them. The SwiftUI app and the `crampet` CLI both link `Engine` in-process, so the CLI
does everything the app does (needed for CI).
Two child processes do the heavy lifting:
- **CrampetDriver**, our own XCUITest runner, serves a small HTTP API from inside the simulator.
- **Claude Code** (`claude -p`, with the user's own Claude login by default, ADR-0017; `--bare` only with an API
  key or a cloud provider) runs the agents. It reaches the device only through Crampet's MCP tool endpoint, which
  is served in-process.

Deterministic runs never touch an LLM.
Details: [docs/02-architecture.md](docs/02-architecture.md).

## Target repo layout

Everything below exists, except `drivers/android/`, which is created when work starts. Paths in the docs written as `Sources/<Module>` or `Tests/<Module>Tests` are under `packages/core/`.

```
Crampet.xcworkspace              opens everything in Xcode: core, ui, the Mac app, the CLI, the driver, the sample app
packages/core/                   SwiftPM package `Crampet` (ADR-0015): every module below; Package.swift, Sources/, Tests/
  Sources/                       one folder per module; module name = `Crampet` + folder (Flows/ → CrampetFlows)
  # shared primitives
  Primitives/                  what every context shares: ids, errors, platform, UI roles, geometry, secret redaction
  YAML/                        strict reading + canonical writing of Crampet's YAML files (ADR-0013); only Yams user
  # infrastructure (ADR-0011)
  Processes/                   child processes: signals, timeouts, line-streamed output
  HTTP/                        loopback HTTP/1.1 server on SwiftNIO (driver API + MCP endpoint)
  # core domain (pure, Linux-buildable)
  Flows/                         the flow file: steps, selectors + grades, patches, YAML codec, Maestro export
  Execution/                     deterministic runs: the interpreter, selector matching, results, divergences
  Authoring/                     authoring session, plan, deterministic synthesis; agent ports
  Healing/                       (M11) heal proposals, triage, heal policy, patch invariants; agent ports
  # supporting domain (pure, Linux-buildable)
  Projects/                      the project under test: crampet.yaml, targets, environments; build/secret ports
  Device/                        a platform-neutral device: element tree, snapshots, identity queries; ports
  # published language
  Driver/                        driver HTTP API, shared by host and on-device driver (one module, two folders):
    API/                         Codable wire types: commands, payloads, envelope (published language)
    Server/                      the driver's router, served through HTTP, linked by drivers/ios
  # adapters
  DeviceIOS/                     simctl lifecycle, Xcode tools, XCUITest driver client, driver build/launch/supervision
  Agents/                        the agent backend (spawns claude), roles behind the agent ports, prompts
  AgentTools/                    the MCP device tools agents act through; guards, trace recording (M2)
  Persistence/                   on disk: .crampet folder, flow files, SQLite index, sessions, event logs
  Secrets/                       variables and secrets: env vars, then .crampet/env/<name>.env (D39, D40)
  # application layer
  Engine/                        use cases, sessions, orchestration, policies, budgets; the `Engine` façade
  Tests/                         Tests/<Folder>Tests (target Crampet<Folder>Tests); E2E gated by CRAMPET_E2E=1
                                 fakes shared by test targets: Tests/<Folder>TestSupport (target Crampet<Folder>TestSupport)
packages/ui/                     SwiftPM package `CrampetUI`, the Mac app's UI (ADR-0014): design system, agent feed
                                 components, Workspace (reducers over recorded logs), features; recorded sessions in
                                 Fixtures/
apps/macos/                      the Mac app (scheme CrampetMac, product Crampet.app): its composition root
apps/cli/                        SwiftPM package `CrampetCLI`: the `crampet` executable (swift-argument-parser) + its tests
drivers/ios/                     CrampetDriver: a host app + UI-test bundle serving the driver HTTP API
drivers/android/                 (future) Kotlin instrumentation driver, same HTTP API
spikes/                          throwaway spike code (findings go to docs/spikes/)
fixtures/sample-ios-app/         SwiftUI fixture app for spikes, contract tests and evals
fixtures/recordings/             recorded sessions the Rust tests and previews read
docs/                            design docs + ADRs (docs/adr/)
```

## Hard boundaries (do not violate without a new ADR)

1. **The app and CLI contain no business logic.** They call the `Engine` actor (module `CrampetEngine`). If it would be needed in CI, it goes in `packages/core`.
2. **Only `DeviceIOS` knows about simctl, xcodebuild-for-driver or the driver's HTTP API** on the host side (`Driver`
   holds the shared wire types and the server that runs inside the driver). Everything else uses the `Device` context: its ports (`DeviceLifecycle`, `UIDriver`), `DeviceSession` and the platform-neutral `ElementNode` model.
3. **Only `Agents` spawns `claude` or talks to an LLM.** Authoring and Healing own the agent ports (`Planner`, `Explorer`, `SynthesisReviewer`; `Triager`, `Healer` to come); `Agents` implements them behind `AgentBackend`. `Engine` passes the `AgentTools` endpoint (URL + token) to `Agents`, which never imports `AgentTools`.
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
10. **Keep non-Apple-specific modules Linux-buildable** (no AppKit/Security/XCTest imports in `Primitives`, `YAML`, `HTTP`, `Driver`, the domain contexts `Flows`, `Execution`, `Authoring`, `Healing`, `Projects`, `Device`, and the `Secrets` adapter). Platform code lives in adapters. Engine doesn't build on Linux yet: it imports `DeviceIOS` (#170). `Processes` and `HTTP` are infrastructure: only adapters and `Driver/Server` import them, never domain contexts ([ADR-0011](docs/adr/0011-shared-processes-and-http-modules.md)).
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
- The app is its own design reference (D67): check a screen's layout and spacing in its previews over the recorded
  sessions. "The prototype" in older comments is the [Crampet for Mac](https://claude.ai/artifact/523RPnAv3RCSfPe5gXnWMZ)
  artifact the window was ported from, which isn't kept in step.
- UI spacing uses one `Space` step as it is (Tailwind's 4 pt scale). A value between steps rounds to the nearest
  step; never add two.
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
- Dependencies are deliberately few: swift-argument-parser, Yams (`YAML` only), GRDB, the official MCP Swift SDK, swift-subprocess (`Processes` only), SwiftNIO (`HTTP` only). Any new dependency needs a line in the relevant ADR. The Rust rebuild's dependencies are listed in ADR-0018; adding one beyond that list needs a line there too.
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
- Docs hold what the code can't show: decisions, invariants, and the behaviour a contract promises (the driver's wire
  API, a session's lifecycle, the CLI's exit codes). They don't copy the code: no signature sketches, field lists,
  type inventories, file trees or option lists; name the file, whose doc comments are the reference. Plans are
  issues and [docs/10-roadmap.md](docs/10-roadmap.md), not "not built yet" notes.

## Commands

`scripts/check.sh` is the one-shot gate before pushing: it runs the checks below that the change touches since
`origin/main` (`--base <ref>` for another base, `--all` for every check, `--fix` to format first, `--e2e` to add the
simulator suites, `--parity` to compare the Rust CLI with `contracts/baseline/`, `--list` to print the plan) and logs
to `.build/checks/`. `.claude/skills/` holds the
`crampet-checks`, `crampet-ticket` and `crampet-cleanup` skills.

```bash
swift build --package-path packages/core          # every module
swift test --package-path packages/core           # unit tests (Swift Testing)
swift test --package-path packages/ui             # the Mac app's reducers over recorded logs, design system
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

# the Rust workspace (crates/; toolchain pinned by rust-toolchain.toml; `source ~/.cargo/env` if cargo isn't found)
cargo build --workspace
cargo nextest run --workspace                      # every crate's tests, the dependency-rule test included
cargo fmt --all --check
cargo clippy --workspace --all-targets -- -D warnings
cargo run -p crampet-app                           # the desktop app (CRAMPET_STORE=<folder> for a scratch store)
docker run --rm --init -v "$PWD":/src -w /src rust:1.100 cargo test --workspace   # the Linux run (--init reaps the process-tree tests' orphans)
swift test --package-path drivers/ios/CrampetDriverCore                     # the driver's package, contracts/driver included
scripts/parity/compare.sh --cli target/debug/crampet   # a CLI against contracts/baseline (--e2e --device-id <udid>: the soak)
scripts/package.sh                                 # this OS's packages, into .build/package/ (packaging/README.md)

# once per clone: enforce conventional commit messages
git config core.hooksPath .githooks

# formatting
swift format -i -r packages/core/Package.swift packages/core/Sources packages/core/Tests packages/ui/Package.swift packages/ui/Sources packages/ui/Tests apps/cli/Package.swift apps/cli/Sources apps/cli/Tests apps/macos/CrampetMac drivers/ios fixtures/sample-ios-app
swift format lint -r --strict packages/core/Package.swift packages/core/Sources packages/core/Tests packages/ui/Package.swift packages/ui/Sources packages/ui/Tests apps/cli/Package.swift apps/cli/Sources apps/cli/Tests apps/macos/CrampetMac drivers/ios fixtures/sample-ios-app
```

Add `CODE_SIGNING_ALLOWED=NO` to xcodebuild commands when there's no signing identity (e.g. CI).

To look at the app, build with `-derivedDataPath .build/xcode` and open
`.build/xcode/Build/Products/Debug/Crampet.app`. A copy run from Xcode shares the bundle id and, when paused in the
debugger, blocks screen captures of the app: quit it first.

CI (`.github/workflows/ci.yml`, triggered by hand while the `xcode-27` runner's credits are out; its PR and `main` triggers
are commented in place, and skip docs-only changes) runs the macOS commands above on that runner. E2E tests and the Linux checks below are not run in CI. A second workflow, `commits.yml`, checks
commit messages (also manual for now; run `scripts/check-commit-range.sh --check-issues origin/main` locally). A third,
`rust.yml`, runs the Rust commands on GitHub-hosted macOS, Linux and Windows runners for every PR that touches the
workspace, `contracts/` or the fixtures, and opens the app on each, uploading screenshots (`scripts/smoke-app.sh`); the Swift `DriverContractTests` stay local (`scripts/check.sh` runs them).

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
| [13-rust-rebuild](docs/13-rust-rebuild.md) | Anything in the Rust rebuild: crates, conventions, GPUI app, phases |
| [adr/](docs/adr/README.md) | Why things are the way they are |

The big docs (02, 03, 04, 06, 08) open with a **Map** of their sections: read the section you need, not the whole file.
`05-device-layer` and `11-decisions` are indexes over `docs/device-layer/` and `docs/decisions/`: open the part you need. Look a decision up by ID (`grep -rn '^| D44 ' docs/decisions/`; the index is in [11-decisions](docs/11-decisions.md)). `docs/spikes/` is archive: don't read it for current behaviour.
