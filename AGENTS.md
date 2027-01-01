# AGENTS.md — Crampet

Guidance for coding agents (Claude Code, Codex, etc.) and humans working in this repo.
Read this first, then the doc(s) in `docs/` relevant to your task.

## What Crampet is

An open-source (MIT) app + CLI that turns natural-language descriptions of user journeys into **deterministic,
self-healing e2e tests** for mobile apps: iOS, Android and React Native. It's written in Rust and runs on macOS,
Linux and Windows (D73); iOS targets need a macOS host.

Loop: *describe → an AI agent explores the app on a simulator → a human approves the recording → Crampet
synthesises a deterministic flow file → flows run without AI → on failure an agent triages and proposes a
verified fix → a human accepts it*.
Phase 2: the agent also reads the app's codebase and proposes source changes (e.g. accessibility identifiers).

Full vision: [docs/01-vision.md](docs/01-vision.md).

## Current state (keep this short: history is in git, the issues and docs/decisions/)

- **Rust rebuild (D72–D76, [ADR-0018](docs/adr/0018-rust-rebuild-with-gpui.md)):** done up to the cutover; the Swift
  host is gone. The plan, crate map and what the port was checked against are in
  [docs/13-rust-rebuild.md](docs/13-rust-rebuild.md). New features start at M9 (D74).
- **Built:** the run path and authoring. `crampet` has `init`, `inspect`, `build`, `run`, `services`, `background`,
  `device`, `env`, `auth`, `doctor`, `author`, `heal` and `proposals`, all through `Engine`. Of healing (M11),
  `run` heals a failed run into proposals, which `proposals` accepts or rejects, and the app shows them; no CI
  files yet (#55). Not yet: N consecutive verification runs (#33).
- **App (GPUI):** Welcome/Projects, Flows, Runs with the Evidence tab and the live device mirror, Agents (sign-in,
  ADR-0017, and each role's model) and Author, and Environments (the simulator's services,
  D84) and the Heal Inbox. Overview is a placeholder.
- **Fixture:** `fixtures/sample-ios-app`, with hand-written flows in `.crampet/flows/`; the soak needs
  `.crampet/env/local.env` in it.
- **CI:** `rust.yml` runs on every PR that touches the workspace, on the three OSes, and `commits.yml` on every PR.
  `ci.yml` (the iOS driver and fixture) runs by hand only (the macOS runner's credits ran out), so run
  `scripts/check.sh` before pushing. E2E is never run in CI.
- **Android:** not started; it's M10 (#67). The seams and what's still iOS-only are in
  [docs/device-layer/android.md](docs/device-layer/android.md).
- Owner decisions are recorded in [docs/11-decisions.md](docs/11-decisions.md). Don't reopen them without asking.
  The questions still open ([13 §10](docs/13-rust-rebuild.md#10-open-questions)) are owner calls: follow their
  working assumption.
- **Tracking:** work is GitHub issues, not checklists in `docs/`. What's in progress and what's next live only in the
  [milestones](https://github.com/peppesapienza/crampet/milestones) and the
  [project board](https://github.com/users/peppesapienza/projects/3) (pick from its "Ready" column); don't record
  them here. Exit criteria are in [docs/10-roadmap.md](docs/10-roadmap.md). Reference the issue in commits and PRs
  (`Closes #N`) and move it across the board; new work gets an issue with a milestone and an `area:` label, written with
  the `crampet-write-ticket` skill (its sections, in simple English). Design
  changes still go in the docs and ADRs. `.github/workflows/issue-triage.yml` labels `needs-triage` an issue that
  lacks either and comments once; the issue forms in `.github/ISSUE_TEMPLATE/` set the area.

## Architecture in one paragraph

A Cargo workspace holds **all** host behaviour, split into DDD bounded contexts: shared primitives, pure domain
crates (`flows`, `execution`, `authoring`, `healing`, `projects`, `device`), adapters that implement the contexts'
ports (`device-ios`, `agents`, `agent-tools`, `persistence`, `secrets`), and an application layer (`engine`) that
composes them. The GPUI app and the `crampet` CLI both link `engine` in-process, so the CLI does everything the app
does (needed for CI). Two child processes do the heavy lifting:
- **CrampetDriver**, our own XCUITest runner (Swift), serves a small HTTP API from inside the simulator.
- **Claude Code** (`claude -p`, with the user's own Claude login by default, ADR-0017; `--bare` only with an API
  key or a cloud provider) runs the agents. It reaches the device only through Crampet's MCP tool endpoint, which
  is served in-process.

Deterministic runs never touch an LLM.
Details: [docs/02-architecture.md](docs/02-architecture.md).

## Repo layout

The crate in `crates/<folder>` is `crampet-<folder>`. In prose, refer to a crate by its folder name.

```
Cargo.toml                 the workspace: members, shared dependency versions, lints, profiles
crates/
  # shared primitives
  primitives/              what every context shares: ids, errors, platform, UI roles, geometry, secrets
  yaml/                    strict reading + canonical writing of Crampet's YAML files (ADR-0013)
  # infrastructure (ADR-0011)
  processes/               child processes: process trees, timeouts, line-streamed output
  http/                    loopback HTTP/1.1 server
  # core domain (pure)
  flows/                   the flow file: steps, selectors + grades, patches, YAML codec
  execution/               deterministic runs: the interpreter, selector matching, results, divergences
  authoring/               authoring session, plan, deterministic synthesis; agent ports
  healing/                 (M11) heal proposals, triage, heal policy, patch invariants; agent ports
  # supporting domain (pure)
  projects/                the project under test: crampet.yaml, targets, environments; build/secret ports
  device/                  a platform-neutral device: element tree, snapshots, identity queries; ports
  # published language
  driver-api/              the driver HTTP API's wire types
  # adapters
  device-ios/              simctl lifecycle, Xcode tools, driver build/launch/supervision
  driver-client/           the /v1 client every platform's device adapter uses
  agents/                  the agent backend (spawns claude), roles behind the agent ports, prompts
  agent-tools/             the MCP device tools agents act through; guards, trace recording
  persistence/             on disk: .crampet folder, flow files, SQLite index, sessions, event logs
  secrets/                 variables and secrets: env vars, then .crampet/env/<name>.env (D39, D40)
  # application layer
  engine/                  use cases, sessions, orchestration, policies, budgets; the `Engine` façade
  # front-ends
  cli/                     the `crampet` binary
  workspace/               the app's state and pure transitions over session events; no GPUI
  design-system/           tokens, styles, domain-free components on GPUI
  agent-feed/              the agent feed's components
  features/                the screens
  app/                     the desktop app (composition root)
  gallery/                 the components and screens in a window, in place of previews
  # tooling and tests
  architecture/            the dependency rule, as a test
  parity/                  the CLI compared with contracts/baseline
  device-test-support/     fakes shared by tests
contracts/                 driver/: the /v1 wire format, read by Rust and Swift tests; baseline/: what a build must do
drivers/ios/               CrampetDriver (Swift): a host app + UI-test bundle, and its package CrampetDriverCore
fixtures/                  sample-ios-app (SwiftUI), the app under test; recordings/, sessions the tests replay
Crampet.xcworkspace        the driver and the fixture app in one Xcode window
packaging/                 per-OS packaging (scripts/package.sh)
spikes/                    throwaway spike code (findings go to docs/spikes/)
docs/                      design docs + ADRs (docs/adr/)
```

`drivers/android/` (Kotlin, same HTTP API) is created when M10 starts.

## Hard boundaries (do not violate without a new ADR)

1. **The app and CLI contain no business logic.** They call `Engine` (crate `engine`). If it would be needed in CI,
   it goes in `engine` or below.
2. **Only the device adapters (`device-ios`, with `driver-client`) know about simctl, xcodebuild-for-driver or the
   driver's HTTP API** on the host side (`driver-api` holds the wire types; the server runs inside the driver).
   Everything else uses the `device` context: its ports (`DeviceLifecycle`, `UiDriver`), `DeviceSession` and the
   platform-neutral `ElementNode` model.
3. **Only `agents` spawns `claude` or talks to an LLM.** `authoring` and `healing` own the agent ports (`Planner`,
   `Explorer`, `SynthesisReviewer`; `Triager`, `Healer` to come); `agents` implements them behind `AgentBackend`.
   `engine` passes the `agent-tools` endpoint (URL + token) to `agents`, which never depends on `agent-tools`.
4. **No LLM call is ever on the deterministic run path.** `crampet run --heal off` must work with no API key.
5. **Healing never silently rewrites a flow.** It produces a `HealProposal` (patch + evidence + verification runs),
   and applying it is a separate, policy-gated action. See [ADR-0005](docs/adr/0005-healing-produces-proposals.md).
6. **Heals must not weaken assertions.** A heal cannot remove or loosen steps marked `locked` or assertion steps;
   such cases are escalated as suspected regressions.
7. **Secrets never enter model context.** Agents use `fill_secret(ref, name)`; the tool layer resolves the value and
   event logs redact it.
8. **Agents only touch the device through Crampet's MCP tools.** Claude Code's built-in tools are denied for device
   roles. Only the phase-2 code role gets file tools, and only inside a git worktree.
9. **The host decides *which* element; the driver re-finds it by identity and acts on it in the same request.**
   - Selector matching lives in `SelectorMatcher` in `execution` (a flows `ElementSelector` × a device `Snapshot` →
     `ElementNode`). `device` knows only elements and exact-match `ElementQuery`s, never selectors.
   - Actions send an exact-match `ElementQuery` with at least one identity key (identifier, label or text); type and
     index only narrow. Never send coordinates from an earlier snapshot.
   - The driver refuses (`TARGET_NOT_FOUND`/`AMBIGUOUS`/`MOVED`) rather than guessing.
   - See [05-device-layer §1.1](docs/device-layer/interfaces.md#11-how-an-action-reaches-an-element).
10. **Every crate builds and is tested on macOS, Linux and Windows** (D73). OS-specific code lives only in adapters
    (and the app) behind `#[cfg(target_os = …)]`, never in domain crates. `unsafe` only in the FFI modules
    `crates/architecture` lists (D78).
11. **Dependency rule: `primitives` ← domain contexts ← adapters ← `engine` ← app & CLI.**
    - Domain crates never depend on adapters, on infrastructure (`processes`, `http`) or on third-party SDKs: only
      on `primitives`, each other, and the pure libraries `crates/architecture` allows. `flows` and `projects` also
      use `yaml`, because the flow file and `crampet.yaml` are those contexts' published languages
      ([ADR-0013](docs/adr/0013-shared-yaml-module.md)).
    - Ports (repositories, `BuildStrategy`, `SecretProvider`, device and agent ports) are traits owned by the crate
      that needs them. Adapters implement them; `engine` wires them together.
    - `crates/architecture` checks the crate graph; a new crate fails it until it's classified there.
      See [ADR-0010](docs/adr/0010-ddd-bounded-contexts.md) and
      [02-architecture §2.1](docs/02-architecture.md#21-context-map--dependency-rule).

## What can't change

These are contracts, shared with projects people already have and checked by the tests
([13 §2](docs/13-rust-rebuild.md#2-what-must-not-change)): the flow file (to the byte), `crampet.yaml`, `.crampet/`,
the sqlite schema, `events.ndjson`, the driver API `/v1` (`contracts/driver/`), the MCP tools and the agents'
prompts, and the CLI's surface (`contracts/baseline/`).

## Conventions

- Commits: [Conventional Commits](https://www.conventionalcommits.org/en/v1.0.0/), `type(scope)!: subject`.
  - Types: `feat`, `fix`, `docs`, `style`, `refactor`, `perf`, `test`, `build`, `ci`, `chore`, `revert`.
  - Scope is optional and lowercase; use the crate folder (`flows`, `device-ios`, `engine`, `cli`) or `app`,
    `driver`, `fixture`, `docs`. `!` marks a breaking change.
  - Every commit links a GitHub issue on its own line in the body or footer: `Closes #N` when it finishes the issue,
    `Refs #N` when it's a step towards it (`Fixes` and `Resolves` also work). No issue yet? Create one first
    (milestone and `area:` label). A reference in the subject (`(#3)`) doesn't count. Merge and revert messages are
    exempt.
  - GitHub PRs are rebase-merged, so every commit lands on `main` as written: squash `fixup!`/`wip` commits
    (`git rebase -i --autosquash`) before merging.
  - `.githooks/commit-msg` enforces this through `scripts/check-commit-message.sh`. Enable it once per clone with
    `git config core.hooksPath .githooks` (a worktree shares the clone's config).
  - `scripts/check-commit-range.sh origin/main` checks a branch's commits; CI's `commits.yml` adds `--check-issues`.
- Formatting and lints: `rustfmt` (`max_width = 100`) and `clippy -D warnings` (pedantic). Turn a lint off where it
  fires, with `#[expect(…, reason = "…")]`, not `#[allow]`: it warns once it's no longer needed. `#[allow]` is for one
  that fires only in some builds. Code that ships doesn't `unwrap`: it returns an error, or says with `expect` why it
  can't fail. A poisoned lock is taken anyway (`unwrap_or_else(PoisonError::into_inner)`).
- Comments say *why*, not *what*: a constraint, a measured fact, a decision (`D21`, `ADR-0013`), a gotcha or an
  invariant the code can't show. Don't write one that restates a name or signature, narrates the next line, or
  repeats a doc in `docs/`: link it instead. Keep doc comments to one to three lines; reach for a bulleted block only
  for a spec the types can't carry. When you touch a comment, tighten it. No file headers naming an author or date.
- Long strings (messages, hints, help text) are one literal with `\` line continuations, never literals joined.
- Concurrency: types are `Send + Sync`; a stateful service owns its state behind a `std::sync::Mutex`, a
  `tokio::sync::Mutex` only when a guard is held across an `.await` (tokio's advice), or runs as a task with a
  channel. No global mutable state. A `tokio::spawn` needs a comment saying why structured concurrency
  (`JoinSet`, scoped tasks) doesn't fit. Stop child processes with `stop_escalating` (`processes`), which takes the
  whole tree, not by hand.
- Dependencies: take parameters as `impl Trait`; store injected ones as `Arc<dyn Trait>`, defaulting to the real one
  where the crate has it. Make a type generic only when its callers use the concrete type.
- Types: behaviour with a receiver lives on the type it's about (inherent methods, `From`, `Display`; extension traits
  private to the adapter). Without one, it's a free function in the topic's module, which is its namespace. A type
  that only makes sense with another goes in its submodule, in `<owner>/<topic>.rs`.
- Modules: a module with submodules is `<name>/mod.rs` (`clippy::self_named_module_files` holds it), and its unit
  tests are `#[cfg(test)] mod tests;` in `<name>/tests.rs`. Integration tests go in the crate's `tests/`.
- Values from outside Crampet whose set can grow (a CLI's statuses, the driver's element types) are newtypes over
  `String` with associated consts and `#[serde(transparent)]`, so a new value still decodes. Enums are for sets
  Crampet owns (`Role`, the error codes).
- Decode external formats tolerantly and in one pass. Their wire shapes are private `serde` structs in the decoding
  module, converted with `TryFrom`; a missing required field drops the item rather than defaulting it to `""`.
- A type that holds a secret (an API key, a bearer token) keeps it in `Secret<T>` or writes its own `Debug` that
  redacts it, and has no `Display`. Secrets never enter model context either (boundary 7).
- Errors: `CrampetError { code, message, hint? }` (primitives) with a closed `code` enum. Adapters turn errors from
  below (I/O, a child process, a decoder) into `CrampetError`s with their context's code, keeping the original as
  the `source()` (`with_source`, `wrapping`). An error knows where it was made: a helper that returns one is
  `#[track_caller]`, called directly or from a closure (passed as a function value, it reports a std file). A log
  writes `{error:#}`, which adds the place and the chain of causes; neither is encoded, and `redacting` drops the
  causes. Cancellation is a dropped
  future or a `CancellationToken`, never wrapped into a `CrampetError`.
- Paths: `Path`/`PathBuf` and `directories` for per-OS locations, never POSIX string paths; don't assume signals or
  `~/Library`. Files Crampet writes use LF.
- Events: every long-running session (authoring, run, heal) writes an append-only NDJSON event log. UI state is a
  projection of it.
- Logging: the `tracing` macros, for whoever debugs Crampet itself (events are the user's record). The app and the CLI
  pick the level with `CRAMPET_LOG` (the app writes `warn` and up by default).
  - `error`: a failure the user sees. `warn`: one Crampet swallows or works around. `info`: a session's milestones,
    with how long they took (a run or authoring session starts and ends, a build, a boot, an install, the driver
    starting, an agent's turn): a handful of lines per session, a few per step at most. `debug`: what explains a
    failure (each driver request, child process, MCP tool call, step). No `trace` yet.
  - Values go in fields (`info!(flows = 3, elapsed_ms = 812, "run started")`). Log ids, names, codes, counts,
    durations and paths: never a secret, typed text, a prompt, a model's output, an element tree or an event payload.
  - Performance: a disabled macro costs an atomic load and evaluates nothing, so its arguments may cost what they
    like. Nothing at `info` or above runs per frame, per element or per streamed line; nothing logs inside a loop
    over a snapshot. No `#[instrument]`, and no `format!` outside the macro just to log.
- UI: spacing uses one `Space` step as it is (Tailwind's 4 pt scale); a value between steps rounds to the nearest,
  never add two. The app is its own design reference (D67): check a screen in the `gallery` over the recorded
  sessions.
- Dependencies are deliberately few: ADR-0018 lists them, and adding one beyond that list needs a line there.
  `cargo deny check` holds them to `deny.toml`: no known vulnerability or yanked release, and only the licences and
  git sources it lists.
- Tests: `cargo nextest`. The suite is small on purpose: the golden path, the edge cases and the contracts, not
  coverage. Look for a test to extend before you add one.
  - A test is one behaviour, named as a sentence, in `// Given`, `// When` and `// Then` blocks; each comment says what
    in a few words (`// Given a field that already has text`). Leave out an empty Given. Cases that differ only in
    their values are one test over a table, and the assert's message names the row.
  - A test doesn't wait real time it doesn't need: give it a short `SessionTiming`, or pause tokio's clock.
  - A crate's integration tests are one binary, `tests/it/main.rs`, and its simulator suites another,
    `tests/e2e/main.rs`: a new file is a `mod` there, because each binary is another link.
- Tests that need a simulator or Xcode are `#[ignore]`d and skip unless `CRAMPET_E2E=1`.
  One simulator runs one XCUITest session at a time: parallel E2E runs (two worktrees, two agents) each pass their
  own simulator's UDID in `CRAMPET_E2E_DEVICE_ID` (default: an "iPhone 17").
- Swift (the driver and the fixture app only): `swift format` with `.swift-format` (2 spaces, 100 columns), Swift 6
  strict concurrency.
- When you change a boundary, an interface or the flow format, update the matching doc in `docs/`. New architectural
  decisions get an ADR (template in `docs/adr/README.md`).
- Docs hold what the code can't show: decisions, invariants, and the behaviour a contract promises (the driver's wire
  API, a session's lifecycle, the CLI's exit codes). They don't copy the code: no signature sketches, field lists,
  type inventories or option lists; name the file, whose doc comments are the reference. Plans are issues and
  [docs/10-roadmap.md](docs/10-roadmap.md), not "not built yet" notes.

## Commands

`scripts/check.sh` is the one-shot gate before pushing: it runs the checks the change touches since `origin/main`
(`--base <ref>` for another base, `--all` for every check, `--fix` to format first, `--e2e` to add the simulator
suites, `--parity` to compare the CLI with `contracts/baseline/`, `--list` to print the plan) and logs to
`.build/checks/`. `.claude/skills/` holds the `crampet-write-ticket` (write or refine an
issue), `crampet-ticket` (build one), `crampet-checks` and `crampet-cleanup` skills.

```bash
# the workspace (toolchain pinned by rust-toolchain.toml; `source ~/.cargo/env` if cargo isn't found)
cargo build --workspace
cargo nextest run --workspace                      # every crate's tests, the dependency-rule test included
cargo fmt --all --check
cargo clippy --workspace --all-targets -- -D warnings
cargo deny check                                   # vulnerabilities, licences, sources (cargo install --locked cargo-deny)
cargo run -p crampet-cli --bin crampet -- --help   # the CLI from its sources
cargo run -p crampet-app                           # the desktop app (CRAMPET_STORE=<folder> for a scratch store)
cargo run -p crampet-gallery --bin gallery         # every component and screen, over recorded data
docker run --rm --init -v "$PWD":/src -w /src rust:1.100 cargo test --workspace   # the Linux run (--init reaps the process-tree tests' orphans)
scripts/parity/compare.sh --cli target/debug/crampet   # a CLI against contracts/baseline (--e2e --device-id <udid>: the soak)
scripts/package.sh                                 # this OS's packages, into .build/package/ (packaging/README.md)

# the iOS driver and the fixture app (macOS)
swift test --package-path drivers/ios/CrampetDriverCore    # the driver's package, its side of contracts/driver included
xcodebuild -project drivers/ios/CrampetDriver.xcodeproj -scheme CrampetDriver -destination 'generic/platform=iOS Simulator' build-for-testing
xcodebuild -project fixtures/sample-ios-app/SampleApp.xcodeproj -scheme SampleApp -destination 'generic/platform=iOS Simulator' build
swift format -i -r drivers/ios fixtures/sample-ios-app
swift format lint -r --strict drivers/ios fixtures/sample-ios-app

# once per clone: enforce conventional commit messages
git config core.hooksPath .githooks
```

Add `CODE_SIGNING_ALLOWED=NO` to xcodebuild commands when there's no signing identity (e.g. CI).

CI: `rust.yml` runs fmt, clippy, the tests and the parity comparison on GitHub-hosted macOS, Linux and Windows
runners for every PR that touches the workspace, `contracts/` or the fixtures, and opens the app on each, uploading
screenshots (`scripts/smoke-app.sh`). `commits.yml` checks the commit messages of every PR. `ci.yml` builds and tests
the driver and the fixture, and is started by hand while the runner's credits are out. `package.yml` runs by hand or
on the `package` label.

## Docs index

| Doc | Read when |
|---|---|
| [01-vision](docs/01-vision.md) | You need product context, goals/non-goals, glossary |
| [02-architecture](docs/02-architecture.md) | Any cross-crate change |
| [03-domain-model](docs/03-domain-model.md) | Touching entities or state machines |
| [04-flow-format](docs/04-flow-format.md) | Touching flow files, runner, synthesiser, exporters |
| [05-device-layer](docs/05-device-layer.md) | Touching the device ports, CrampetDriver, simctl, Android plans |
| [06-agents](docs/06-agents.md) | Touching prompts, tools, Claude Code integration, budgets |
| [07-healing](docs/07-healing.md) | Touching triage/heal/proposal logic |
| [08-interfaces](docs/08-interfaces.md) | Touching driver HTTP API, MCP tools, engine API, CLI |
| [09-macos-app](docs/09-macos-app.md) | Touching the app |
| [10-roadmap](docs/10-roadmap.md) | Milestone goals and exit criteria (tasks live in [GitHub issues](https://github.com/users/peppesapienza/projects/3)) |
| [11-decisions](docs/11-decisions.md) | Before making a call that belongs to the owner |
| [12-references](docs/12-references.md) | External tools, prior art, verified facts |
| [13-rust-rebuild](docs/13-rust-rebuild.md) | The crate map, the app on GPUI, how the port was checked |
| [benchmarks/](docs/benchmarks/README.md) | Speed, reliability and authoring against Maestro and agent-device; rerunning it |
| [adr/](docs/adr/README.md) | Why things are the way they are |

The big docs (02, 03, 04, 06, 08) open with a **Map** of their sections: read the section you need, not the whole file.
`05-device-layer` and `11-decisions` are indexes over `docs/device-layer/` and `docs/decisions/`: open the part you need. Look a decision up by ID (`grep -rn '^| D44 ' docs/decisions/`; the index is in [11-decisions](docs/11-decisions.md)). `docs/spikes/` is archive: don't read it for current behaviour.
