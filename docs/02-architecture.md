# 02 — Architecture

> **Map** (read a section, not the file)
> - §1 shape of the system (diagram) · §2 modules and responsibilities · §2.1 context map and dependency rule
> - §3 the three pipelines (authoring, run, heal) · §4 how an agent turn flows
> - §5 data and persistence: §5.1 the `crampet.sqlite` index, §5.2 session folders and event logs
> - §6 cross-cutting: determinism, test data, auth walls, environments and secrets, security of agent actions, observability and cost, concurrency
> - §7 extensibility seams (Android, React Native, web)

> **Rebuild under way** ([ADR-0018](adr/0018-rust-rebuild-with-gpui.md), [13-rust-rebuild](13-rust-rebuild.md)): the
> host side is being rebuilt in Rust for macOS, Linux and Windows, with a GPUI app, and Android and React Native come
> with it (D73). The shape below carries over (each module becomes a crate, the
> `Engine` façade stays), but the Swift module and type names in this doc describe the current Swift tree.

## 1. Shape of the system

```mermaid
flowchart LR
  subgraph Host["Crampet process (app or CLI) — Swift"]
    APP[Crampet.app<br/>SwiftUI features] --> ENG
    CLI[crampet CLI<br/>CI / terminal] --> ENG
    ENG[Engine<br/>use cases · sessions · event streams · policies]
    ENG --> PROJ[Projects<br/>inspector · BuildStrategy port]
    ENG --> AUTH[Authoring<br/>Synthesizer · agent ports]
    ENG --> EXE[Execution<br/>Runner · SelectorMatcher]
    ENG --> HEAL[Healing<br/>triage · invariants · proposals]
    ENG --> AGT[Agents<br/>ClaudeCodeCLI · roles]
    ENG --> TOOLS[AgentTools<br/>device tools · HTTP on 127.0.0.1]
    ENG --> PER[Persistence<br/>GRDB · artifacts · event logs]
    ENG --> SEC[Secrets<br/>env vars / env/*.env]
    ENG --> DIOS
    AGT -. implements ports .-> AUTH
    AGT -. implements ports .-> HEAL
    AUTH & EXE & HEAL --> FLOW[Flows<br/>Flow · YAML · FlowPatch · export]
    EXE --> DEV
    TOOLS --> DEV
    DIOS[DeviceIOS<br/>simctl · driver client] -. implements ports .-> DEV[Device<br/>ElementNode · DeviceSession · ports]
  end

  AGT -- spawns --> CC[claude -p<br/>stream-json · API key or Claude login]
  CC -- MCP tool calls --> TOOLS
  CC --> API[(Anthropic API /<br/>Bedrock / Vertex)]
  DIOS -- simctl --> SIM[(iOS Simulator)]
  DIOS -- HTTP /v1 --> DRV[CrampetDriver<br/>XCUITest bundle in simulator]
  DRV --> SIM
  PROJ -. BuildStrategy .-> XC[xcodebuild]
  PER --> FS[(.crampet/ in app repo<br/>~/Library/Application Support/Crampet)]
```

**One brain, two front-ends, two helper processes.**
- All behaviour lives in the modules of `packages/core` (ADR-0015). The app and the CLI link them in-process, so there is no
  IPC or protocol codegen between them, and the CLI can do everything the app does.
- **CrampetDriver** (on-device, XCUITest) provides only UI snapshots and primitive input.
- **Claude Code** runs agent conversations and calls back into Crampet's MCP endpoint for every device action.

Why all-Swift: [ADR-0001](adr/0001-all-swift-core.md). Why our own driver: [ADR-0002](adr/0002-own-xcuitest-driver.md).
Why Claude Code as the agent runtime: [ADR-0007](adr/0007-claude-code-agent-backend.md).

## 2. Modules and responsibilities

The package is split into DDD bounded contexts ([ADR-0010](adr/0010-ddd-bounded-contexts.md)). Each module lives in
`Sources/<Folder>/` and its module (import) name is `Crampet` + folder name. Prose refers to modules by folder name.

| Kind | Folder | Responsibility | Depends on |
|---|---|---|---|
| Primitives | `Primitives` | What every context shares: typed ids, `CrampetError`, the platform, the UI vocabulary flows and devices share (roles and permissions, D18), plain-point geometry (platform code converts to CoreGraphics at its edge), and the one secret-value redactor every snapshot and logged event uses (boundary 7) | — |
| Infrastructure | `Processes` | Child processes with timeouts, signals and line-streamed output; each runs in a process group of its own, so a terminal's Ctrl-C reaches only crampet, and is stopped by escalating SIGINT → SIGTERM → SIGKILL ([ADR-0011](adr/0011-shared-processes-and-http-modules.md)) | Primitives, swift-subprocess |
| Shared | `YAML` | Strict reading of Crampet's YAML files (an unknown key is an error with file, line and column, D17) and the canonical writers' layout. The only module that imports Yams ([ADR-0013](adr/0013-shared-yaml-module.md)) | Primitives, Yams |
| Infrastructure | `HTTP` | The loopback HTTP/1.1 server that serves the driver API and the MCP endpoint ([ADR-0011](adr/0011-shared-processes-and-http-modules.md)) | SwiftNIO |
| Core domain | `Flows` | The flow file: the flow aggregate, its steps and selectors with their grades, templates, patches by step id and their diffs, the YAML codec and canonical writer, Maestro export, and a project's flows checked as a set (D32) | Primitives, YAML |
| Core domain | `Execution` | Deterministic runs: the run aggregate and its results and divergences, the interpreter, and matching a selector against a snapshot | Primitives, Flows, Device |
| Core domain | `Authoring` | The authoring session's state machine (D50) and plan (D52), deterministic synthesis of a recording into a flow, and the agent ports it drives | Primitives, Flows, Device, Execution |
| Core domain | `Healing` | M11, the patch invariants so far: heal proposals, triage, heal policy, the patch invariants, and the agent ports | Primitives, Flows, Device, Execution |
| Supporting | `Projects` | The project under test: its descriptor and kind, `crampet.yaml` (strict reader and canonical writer), targets, environments, builds, and detecting what a folder holds (iOS, RN, Expo, Flutter, Android, web) | Primitives, YAML |
| Supporting | `Device` | A platform-neutral device: the element tree and snapshots (with the agent's view and secret redaction), exact identity queries and actions, the lifecycle and driver ports, and a device session (refs, waits, effect checks, live frames, D62) | Primitives |
| Published language | `Driver` | `API/`: the driver HTTP API's wire types, shared with the on-device CrampetDriver (and a future Kotlin driver). `Server/`: its router, linked only by `drivers/ios` | Primitives, HTTP |
| Adapter | `DeviceIOS` | iOS behind the Device and Projects ports: simctl, the driver's client and its build, cache, launch and supervision, snapshot normalisation, Xcode tools, `xcodebuild` builds (D47) and reading Xcode projects | Primitives, Projects, Device, Driver, Processes |
| Adapter | `Agents` | The agent backend and its roles behind the Authoring and Healing ports, prompts and output schemas. **The only module that spawns `claude`** | Primitives, Flows, Device, Authoring, Healing, Processes |
| Adapter | `AgentTools` | The MCP device tools agents act through, served in-process over HTTP on 127.0.0.1 with a per-session path and bearer token; one secret scope per session that redacts every result; guards and trace recording (M2) | Primitives, Device, Projects, HTTP, MCP SDK |
| Adapter | `Persistence` | Everything on disk: a checkout's `.crampet` folder and its flow files, the `crampet.sqlite` index (§5.1, D37), flow versions (D23), session folders, evidence (D65) and event logs (§5.2), each with a single writer ([ADR-0016](adr/0016-session-lock-for-orphaned-sessions.md)) | Primitives, Flows, Device, Execution, Healing, Projects, GRDB |
| Adapter | `Secrets` | An environment's variables and secrets: the process environment, then its gitignored `.crampet/env/<name>.env` (D39, D40). Linux-buildable | Primitives, Projects |
| Application | `Engine` | Use cases, sessions as state machines, orchestration (build → device → run → heal, verification loops), event streams (D51), policies and budgets. Its façade is the `Engine` actor | everything above |
| CLI | `apps/cli` | The `crampet` executable: each command calls `Engine` ([08 §4](08-interfaces.md#4-cli-crampet)) | Engine, ArgumentParser |
| App | `apps/macos` | The SwiftUI app over `Engine`: a composition root, with its UI in the `CrampetUI` package (`packages/ui`, [ADR-0014](adr/0014-macos-ui-package.md)) | Engine, Primitives, the domain modules it shows |

Each module is a library product (`Package.swift`), except `Persistence` and `Secrets`, which only `Engine` links.
Tests live in `Tests/<Folder>Tests`; fakes several test targets share live in a non-product `Tests/<Folder>TestSupport`
target (`package` access).

### 2.1 Context map & dependency rule

```mermaid
flowchart TB
  subgraph FE[Front-ends]
    APP[Crampet.app]
    CLI[crampet CLI]
  end
  ENG[Engine<br/>application layer · composition]
  subgraph AD[Adapters]
    DIOS[DeviceIOS]
    AGT[Agents]
    TOOLS[AgentTools]
    PER[Persistence]
    SEC[Secrets]
  end
  subgraph CORE[Core domain]
    FLOW[Flows]
    EXE[Execution]
    AUTH[Authoring]
    HEAL[Healing]
  end
  subgraph SUP[Supporting domain]
    PROJ[Projects]
    DEV[Device]
  end
  DP[Driver<br/>published language + driver server]
  SK[Primitives]
  YML[YAML<br/>strict reading · canonical writing]
  subgraph INF[Infrastructure]
    PROC[Processes]
    HTTP[HTTP]
  end

  APP --> ENG
  CLI --> ENG
  ENG --> AD
  ENG --> CORE
  ENG --> SUP
  EXE --> FLOW
  EXE --> DEV
  AUTH --> FLOW
  AUTH --> DEV
  AUTH --> EXE
  HEAL --> FLOW
  HEAL --> DEV
  HEAL --> EXE
  DIOS -. implements device ports .-> DEV
  DIOS -. implements XcodeProjectReader .-> PROJ
  DIOS --> DP
  AGT -. implements agent ports .-> AUTH
  AGT -. implements agent ports .-> HEAL
  TOOLS --> DEV
  TOOLS --> PROJ
  PER -. implements repositories .-> CORE
  PER --> PROJ
  SEC -. implements SecretProvider .-> PROJ
  FLOW --> YML
  PROJ --> YML
  CORE --> SK
  SUP --> SK
  DIOS --> PROC
  AGT --> PROC
  TOOLS --> HTTP
  DP --> HTTP
```

Arrows point at the dependency. Every module except `Driver` also depends on `Primitives`; only the
domain-to-Primitives edges are drawn.

- **Dependency rule:** `Primitives` ← domain contexts ← adapters ← `Engine` ← app & CLI. Domain contexts never import
  adapters, infrastructure modules (`Processes`, `HTTP`) or third-party SDKs. Infrastructure is imported only by adapters
  and `Driver/Server`. The one exception is the `YAML` module (Yams), imported by `Flows` and `Projects`: the flow file
  and `crampet.yaml` are those contexts' published languages ([ADR-0013](adr/0013-shared-yaml-module.md)).
- **Ports belong to the context that needs them**: repositories, builds, secrets, Xcode project reading, the device
  and the agent roles. Adapters implement them; `Engine` composes them.
- **Device doesn't know selectors.** `ElementSelector` is a Flows concept. `SelectorMatcher` lives in `Execution` and maps a
  selector onto a Device `Snapshot`; `Device` only knows elements and exact identity queries (`ElementQuery`).
- **Agents doesn't import AgentTools.** `Engine` opens a tool session in `AgentTools` and passes its URL + token to
  `Agents`.
- **One trace type**: `Device`'s `InteractionTrace`, recorded by `AgentTools` (#27) and consumed by Authoring
  (synthesis) and Healing (evidence).

External runtime dependencies:

| Dependency | Role | Risk / mitigation |
|---|---|---|
| Xcode (`xcodebuild`, `simctl`, XCTest) | Build app under test, build/launch driver, simulator lifecycle | Standard; `doctor` checks versions; driver rebuilt per Xcode version |
| Claude Code CLI (`claude`) | Agent runtime (authoring, heal, phase 2) | Not needed for deterministic runs. Min version + capability check in `doctor`; stream-json parsing isolated in `ClaudeCodeCLI` |
| Anthropic API key (or Bedrock/Vertex creds), or the user's own Claude login | Auth for Claude Code | By default the user's own Claude login in `~/.claude`, or a custom config directory; otherwise variables or a Keychain key (API key or cloud provider: `--bare`). Claude Code keeps the login's token, Crampet never sees it ([ADR-0017](adr/0017-own-claude-login-by-default.md)) |

SwiftPM dependencies: swift-argument-parser, Yams (`YAML` only), GRDB, MCP Swift SDK, swift-subprocess (`Processes` only), SwiftNIO
(`HTTP` only). See [ADR-0011](adr/0011-shared-processes-and-http-modules.md).

## 3. The three pipelines

```mermaid
flowchart TB
  subgraph A[Authoring]
    direction LR
    I[Intent] --> P[Plan] --> X[Operator explores<br/>via MCP tools · InteractionTrace] --> R{Human review}
    R -- feedback --> X
    R -- approve --> S[Synthesise Flow] --> V[Verify ×N<br/>deterministic] --> G[(Golden flow<br/>committed to repo)]
    V -- nondeterministic --> S
  end
  subgraph B[Run]
    direction LR
    BLD[Build / install] --> RUNR[Interpret flows<br/>no LLM] --> OK[Pass → JUnit]
    RUNR --> F[Divergence<br/>session kept alive]
  end
  subgraph C[Heal]
    direction LR
    F2[Divergence] --> RE[Deterministic checks<br/>+ rerun] --> T[Triage]
    T -- flaky --> FL[Mark flaky]
    T -- environment --> EN[Env report]
    T -- regression --> BUG[Bug report + evidence]
    T -- drift --> H[Healer on live session] --> VV[Verify ×N] --> PR[HealProposal]
    PR --> ACC{Human / policy}
  end
  G --> BLD
  F --> F2
  ACC -- accept --> G
```

State machines: [03-domain-model](03-domain-model.md). Healing policy: [07-healing](07-healing.md).

## 4. How an agent turn actually flows

```mermaid
sequenceDiagram
  participant E as Engine
  participant A as Agents (ClaudeCodeCLI)
  participant C as claude (child process)
  participant M as AgentTools (in-process HTTP)
  participant D as Device (DeviceSession)
  participant I as DeviceIOS (XCUITestUIDriver)
  participant R as CrampetDriver (simulator)
  E->>M: open tool session (token, budget, secrets scope)
  E->>A: Explorer.explore(plan, mcpURL+token)
  A->>C: spawn -p … --mcp-config … --output-format stream-json (--bare for a key or cloud provider)
  C->>M: tools/call observe
  M->>D: observe()
  D->>I: snapshot()
  I->>R: POST /v1/snapshot
  R-->>I: raw tree
  I-->>D: normalized ElementNodes
  D-->>M: Snapshot with refs
  M-->>C: compact text tree (untrusted-content wrapped)
  C->>M: tools/call tap {ref: e12}
  M->>D: tap(node e12) — records ElementFingerprint to InteractionTrace
  C-->>A: stream-json events (text, tool_use, result, cost)
  A-->>E: AgentEvent stream → session event log → UI
```

## 5. Data & persistence

**In the repo of the app under test (committed and reviewed like code):**
```
<app-repo>/.crampet/
  crampet.yaml            # project config: targets per platform, device, environments, policies, agents
  flows/**/*.flow.yaml    # golden flows (Flow IR)
  hooks/                  # optional hook definitions (HTTP requests) for data setup/teardown
  .gitignore              # ignores local/ and env/*.env
  local/                  # (ignored) scratch
  env/<name>.env          # (ignored) an environment's values: NAME=… and SECRET_NAME=… (D40); owner-only
```

**Machine-local (not committed), local only in v1:**
```
~/Library/Application Support/Crampet/
  crampet.sqlite                          # rebuildable index (§5.1)
  settings.json                           # this machine's settings, shared by the app and the CLI
  driver/<crampet-version>/<xcode-build>/<source-hash>/   # CrampetDriver built from sources (.xctestrun) cache (D55); installs ship it built
  builds/<projectId>/<checkout>/          # the app's DerivedData, kept per checkout for incremental builds (D47)
  builds/<projectId>/<checkout>.apps/     # the copies of the built app that builds hand out, a day each (D48)
  projects/<projectId>/sessions/<sessionId>/
    events.ndjson                         # append-only event log (source of truth for the session)
    session.lock                          # held by the session's writer (§5.2)
    artifacts/                            # evidence: snapshots (an element per line, D65), screenshots, logs, transcripts
      <flow-id>/                          # a run's evidence (D30): <flow-id>@2 for a retry
        001-s1.snapshot.json              # every step, in run order (D26)
        001-s1.png                        # with evidence: { screenshots: every-step }
        004-s1~s3.snapshot.json           # step s3 of the flow that step s1 called
        divergence.snapshot.json          # where it stopped
        divergence.png
        crash.ips
```
In CI, `--artifacts-dir <dir>` redirects session directories into the workspace for upload: `<dir>/<sessionId>/` (§5.2).
The Rust build keeps the store in the OS's data folder (`directories`: the path above on macOS, so both builds share
it, `$XDG_DATA_HOME/Crampet` on Linux, `%APPDATA%\Crampet` on Windows), or in `$CRAMPET_STORE` when it's set, so tests
and the parity harness don't touch the real one (`crates/persistence/src/store.rs`).

Rules:
- Only Engine writes to SQLite, through `Persistence`'s repositories. The app and the CLI are separate processes that may
  write at the same time: the store runs in WAL mode with a busy timeout (D37).
- A checkout's `.crampet` folder is found as git finds a repository: the nearest one, with symbolic links resolved so
  one checkout has one root (`ProjectFolder.swift`). `env/` and `.gitignore` belong to `Secrets`.
- Flow files on disk are the source of truth for flow *content*, read afresh on every load (D31, D32); SQLite only
  indexes them and is rebuilt on project open.
- Event logs are the source of truth for session history. `crampet.sqlite` is a rebuildable index of them (D37): every
  row can be rebuilt from `events.ndjson`, so a run's events carry its setup and the canonical text of each flow it runs.
- Repositories are ports owned by their contexts and implemented in `Persistence`, so a shared/team store can be added
  later (commercial candidate) without touching callers.

### 5.1 The index (`crampet.sqlite`)

The schema is the versioned migrations in `Sources/Persistence/Index/IndexStore+Schema.swift`, whose doc comment holds
its naming and type conventions; a shipped migration is never edited, a new one is added. The GRDB records stay
private to Persistence (`IndexRecords.swift`) and map to domain types that know nothing of GRDB.

| Table | Row |
|---|---|
| `projects` | a project this machine has opened (D36) |
| `flow_snapshots` | a distinct canonical flow text; its id is the version (D23) |
| `runs` | a run, with its setup (device, build fingerprint D47, git commit, environment, heal mode) |
| `run_results` | one flow's result in a run, with the version that ran |
| `called_flows` | a flow a result called with `runFlow`, with its version |
| `step_results` | one step of a result |

- Evidence (snapshots, screenshots, crash reports) isn't in the index: it's in the session's `artifacts/` folder, named
  by D30, and found from the run's session, the flow id and the step path.
- A flow text is stored once: a trigger refuses one that's already there; its hash only narrows the lookup, texts are
  compared whole.
- Every column that points at a table of the index is a foreign key (SQLite enforces them). Flow and session ids
  aren't: flows are files, and history keeps the results of a flow that was renamed or deleted; a session is a folder
  and has no table: a run's row names its session (D51).
- GRDB begins every write transaction `IMMEDIATE`, so a writer takes the lock before it reads and waits out another
  process's write (busy timeout) instead of failing on a lock upgrade.
- A finished run is immutable: appending to it or finishing it again is `INVALID_ARGS`, and so is inserting a run whose
  status and finish time disagree. SQLite and decoding errors are `STORAGE_FAILED`.
- Whether a flow changed since its last green result is a comparison of flow versions (or of canonical texts, across
  machines).

### 5.2 Session folders and event logs

A session's folder is `projects/<projectId>/sessions/<sessionId>/` under the store, or `<dir>/<sessionId>/` with
`--artifacts-dir` (`Sources/Persistence/Sessions`). Nothing is created until it's written to.

- **Evidence.** A run's evidence goes into `artifacts/` under its D30 names: snapshots as JSON (pretty-printed, sorted
  keys, times as in the event log), screenshots as they are, crash reports copied. Writing a file again replaces it. A path that would leave `artifacts/` is `INVALID_ARGS`; I/O errors are `STORAGE_FAILED`. Snapshots
  arrive redacted from the runner (D26, `Snapshot.redactingSecrets`).
- **Event log.** `EventLog` is the session's one writer. Each line is an entry (D42):
  ```
  {"seq":2,"at":"2026-10-14T09:12:00Z","event":{"runFlowStarted":{"flowID":"auth.sign-in-open-settings"}}}
  ```
  `seq` counts from 1 and is the line number. The log writes the envelope itself, so its keys stay in this order (the
  number first, the long event last); the event's keys are sorted, so an entry is always the same line. `at` and the
  event's own times are ISO-8601 in UTC, to the second. An append returns the entry decoded from its line, so what
  Engine streams live is what a replay reads, times included; Engine records those times in the index, so a
  rebuilt index matches (D37).
- **Redaction (D43, boundary 7).** The log is opened with the session's secret values and redacts every event before
  encoding it, so `${secrets.NAME}` is all that reaches the file; each event decides which of its strings are free
  text. The driver's output, `artifacts/driver.log`, is redacted with the same values line by line as it's written:
  XCTest logs every text it types (`Type '…' into Application`), cutting one longer than 18 characters to its first
  18 and `...`, which is redacted too (#242), and CI uploads the session's folder (#128).
- **Owner lock.** `session.lock` sits beside the log. The session's writer holds an exclusive `flock` on it (opened
  `O_CLOEXEC`, taken before the log is opened, released after the terminal event and the index are written), and the
  kernel drops it if the process dies. A reader probes with a shared, non-blocking one: refused means the writer is
  alive, granted means it is gone ([ADR-0016](adr/0016-session-lock-for-orphaned-sessions.md)). Engine reports a
  session with a free lock and no terminal entry as `abandoned`; it never appends to someone else's log.
- **Crashes.** A line is written in one call. A crash can leave a torn last line, without its newline:
  reading skips it, and opening the log again cuts it off and numbers on from the last whole line.
  A failed write is truncated away, so a later append never follows a partial line. Lines aren't synced one by one (a
  process crash loses nothing written; a power cut may lose the last few); `close()` syncs.
- **Reading.** A reader asks for the entries from a number on; the lines before aren't decoded.
  A whole line that isn't the entry its position says (edited, out of place) is `STORAGE_FAILED`, as is a missing log.
  Engine replays these, then follows the live stream.

## 6. Cross-cutting concerns

### Determinism
- Pin the device model and OS runtime in `crampet.yaml`. Use a fresh or erased simulator per suite (`simctl erase` optional).
- Disable animations with the app's launch argument (below; no driver API can do it from outside the app), and fix locale, timezone, appearance and status bar (`simctl status_bar override`).
- Pre-grant permissions per flow (`simctl privacy`).
- `clearState` on iOS means uninstall + reinstall (there is no `pm clear` equivalent).
- Explicit waits (`waitFor`, visibility assertions) with timeouts. Synthesised flows never contain raw sleeps.
- A flow becomes golden only after N consecutive clean runs (default 3).

### Test data (decision: shared test users + hooks)
- Environments declare shared test accounts (secrets). Flows may declare `onFlowStart`/`onFlowComplete` HTTP
  hooks to seed or reset backend state (e.g. delete existing single-use cards before generating one).
- Parallel runs could collide on shared users. That is acceptable in v1, which runs on one device.

### Auth walls (decision: in-app test bypass + `ask_user`)
- Crampet recommends a debug-only launch argument, e.g. `-crampetTestMode`, that the app under test honours
  to skip OTP / use a fixed code on staging. Flows pass it via `preconditions.launchApp.arguments`.
- Likewise `-crampetDisableAnimations`: the app calls `UIView.setAnimationsEnabled(false)` at launch. XCTest
  waits for animations after every input, so this is the main speed lever (spike S1: a tab switch 2.3 s → 0.4 s).
  It's opt-in and app-side; Crampet does not use XCTest's private event-synthesis API to skip the wait
  (decision D4).
- During authoring the Operator may `ask_user` for a code as a fallback, but a flow that depends on a human
  code cannot become golden. Phase 2 can propose the bypass as a code change.

### Environments and secrets
- `crampet.yaml` declares each environment and the names its flows may read: `vars:` for `${vars.NAME}`,
  `secrets:` for `${secrets.NAME}` (D35, D40). `crampet run --env <name>` selects one; without it a run has none
  (D41).
- An environment's values are in its gitignored `.crampet/env/<name>.env`, dotenv lines named as the env vars a
  pipeline sets: `NAME=…` for a variable, `SECRET_NAME=…` for a secret. Reading it refuses a name the environment
  doesn't declare; Crampet writes it owner-only (0600) and adds `env/*.env` to `.crampet/.gitignore`. Another dotenv
  file (a pipeline's, a teammate's copy) can be merged into it: `crampet env import`
  ([08 §4](08-interfaces.md#4-cli-crampet)).
- A run looks in two places, in order; an empty env var counts as unset (a pipeline expands a value it doesn't have
  to ""):
  1. The process environment: how CI passes them, and a one-off override locally. A secret is `SECRET_<NAME>` (the
     prefix is the allow-list); a variable is `NAME`, read only when declared, so a flow can't read the runner's
     other env vars into logs (a CI token).
  2. The environment's file. `--var NAME=…` overrides both for a variable.
- The Keychain isn't used for now (D39): a file is simpler, the same on every platform and easy to import. Revisit if
  plaintext at rest becomes a problem; another `SecretProvider` drops in behind the same port.
- The file is plaintext in the working copy, so no agent with file tools may read it: device roles have none
  (boundary 8), and the phase-2 code role works in a fresh git worktree, which has no ignored files.
- Providers hold values only where they must, and print names only (`description`, `debugDescription`,
  `customMirror`). Errors name a bad line of the file by number, never its text.
- Agents only see names; `fill_secret` resolves inside `AgentTools` (via `Projects.SecretProvider`).
- Values are redacted from event logs, traces and Claude transcripts.

### Security of agent actions
Screen text from the app under test is untrusted: server-driven content can carry prompt injections.
- Device roles get **only** Crampet MCP tools. Built-in Claude Code tools are denied, and `claude` runs in an empty scratch directory (with `--bare` for an API key or cloud provider).
- Tool inputs are validated; screen content is wrapped and labelled as untrusted.
- A `dangerousLabels` list blocks taps on matching elements until the user confirms. The agent is told to `ask_user`.
- Budgets cap turns, dollars and minutes.
- The MCP endpoint binds to 127.0.0.1 with a per-session random bearer token.

### Observability & cost
- Every agent session records model, turns, `total_cost_usd` and the Claude transcript path.
- Per-session costs are shown in the UI and stored in SQLite.
- Structured logs use `os.Logger` (app) and JSON lines to stderr (CLI).

### Concurrency
- v1 runs one device and one active session per project.
- `DevicePort` instances are per device session, so parallel devices can come later without changing callers.
- Engine services are actors.

## 7. Extensibility seams (Android, React Native, web)

The rebuild builds the Android and React Native seams below ([13-rust-rebuild §1.1](13-rust-rebuild.md#11-platforms)).
Web apps stay out of scope.

- `ProjectInspector` returns a `ProjectDescriptor` with a `kind` and per-platform `AppTarget`s. Unsupported kinds are reported, not treated as errors. It reads the file tree itself; what only the platform's tools know (an Xcode container's schemes and apps) comes through a port (`XcodeProjectReader`, in `DeviceIOS`), so an Android inspector adds a port and an adapter, not a dependency of `Projects`.
- `BuildStrategy` (a `Projects` port) is chosen per target (`XcodeBuildStrategy` adapter now; `GradleStrategy`, `ExpoStrategy` later). `Engine.Adapters` keeps each platform's build strategy, lifecycle and driver launcher, and a run takes its platform from the project's target (#166).
- `DevicePort` (the `Device` context's `DeviceLifecycle` + `UIDriver` ports) is platform-neutral; what a platform can't do throws `UNSUPPORTED`, and `DeviceCapabilities` flags come with Android (D19). `ElementNode` normalises iOS and Android attributes. A future `DeviceAndroid` adapter sits next to `DeviceIOS`.
- The driver HTTP API is platform-neutral, so a future Kotlin driver implements the same `/v1` endpoints and the host client is reused.
- The Flow IR has per-platform selector overrides and `when: { platform }`. A flow's intents can be re-synthesised per platform ("author once, synthesise per platform").
- `Primitives`, `YAML`, `HTTP`, `Driver`, the domain contexts and `Secrets` stay Linux-buildable (`scripts/linux-modules.sh`) by construction (no adapters, no Apple-only frameworks), because Android CI is cheaper on Linux. Engine, and with it the CLI, doesn't yet: it imports `DeviceIOS` (CryptoKit, Xcode tools). Building it on Linux, with `DeviceIOS` on macOS only, is #170.

Details: [05-device-layer](05-device-layer.md).
