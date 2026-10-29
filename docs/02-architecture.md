# 02 — Architecture

> **Map** (read a section, not the file)
> - §1 shape of the system (diagram) · §2 modules and responsibilities · §2.1 context map and dependency rule
> - §3 the three pipelines (authoring, run, heal) · §4 how an agent turn flows
> - §5 data and persistence: §5.1 the `crampet.sqlite` index, §5.2 session folders and event logs
> - §6 cross-cutting: determinism, test data, auth walls, environments and secrets, security of agent actions, observability and cost, concurrency
> - §7 extensibility seams (Android, React Native, web)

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

| Kind | Folder | Module | Owns | Depends on |
|---|---|---|---|---|
| Primitives | `Primitives` | `CrampetPrimitives` | Typed IDs (`ProjectID`, `FlowID`, `FlowSnapshotID`, `RunID`, `SessionID`, `BuildID`, `ProposalID`…), `CrampetError`, `Platform`, `ArtifactRef`, `Cost`, the UI vocabulary flows and devices share (`Role`, `Permission`: D18), geometry (`Point`, `Size`, `Rect`: plain points, shared by the driver wire format and the domain; platform code converts to CoreGraphics at its edge), `Duration.milliseconds`, `SecretRedaction` (the one secret-value redactor: `Snapshot` and every `LoggedEvent` use it, boundary 7) | — |
| Infrastructure | `Processes` | `CrampetProcesses` | `ProcessCommand`, `ProcessRunning`, `ProcessRunner`, `RunningProcess` (with `stopEscalating`: SIGINT, then SIGTERM, then SIGKILL): child processes with timeouts, signals and line-streamed output, each in a process group of its own so a terminal's Ctrl-C reaches only crampet ([ADR-0011](adr/0011-shared-processes-and-http-modules.md)) | Primitives, swift-subprocess |
| Shared | `YAML` | `CrampetYAML` | Strict reading of Crampet's YAML files (`YAMLFormat`, `ReadError`, the strict `Decoder` helpers: unknown keys are errors with file, line and column, D17) and the canonical writers' layout (`YAMLWriting`). The only module that imports Yams; imported by `Flows` and `Projects` ([ADR-0013](adr/0013-shared-yaml-module.md)) | Primitives, Yams |
| Infrastructure | `HTTP` | `CrampetHTTP` | Loopback HTTP/1.1 `HTTPServer`, `HTTPRequest`, `HTTPResponse` on SwiftNIO; serves the driver API and the MCP endpoint ([ADR-0011](adr/0011-shared-processes-and-http-modules.md)) | NIOCore, NIOPosix, NIOHTTP1 |
| Core domain | `Flows` | `CrampetFlows` | `Flow` aggregate, `Step`, `Step.Action`, `ElementSelector` + grades, `Template`, `FlowPatch` (JSON Patch by step id) + `FlowDiff` (its unified diff), YAML codec + canonical writer, Maestro exporter, `FlowLibrary` (a project's flows, checked as a set: D32), `FlowRepository` port | Primitives, YAML |
| Core domain | `Execution` | `CrampetExecution` | `Run` aggregate, `RunResult`, `StepResult`, `Divergence`, `RecordedResult` (a result as history keeps it), `Runner` (deterministic interpreter), `SelectorMatcher` (ElementSelector × Snapshot → ElementNode), ports `FlowSource` (flows `runFlow` calls; `FlowLibrary` is one) and `RunRepository` | Primitives, Flows, Device |
| Core domain | `Authoring` | `CrampetAuthoring` | `AuthoringSession` (the state machine, D50), `AuthoringEvent`, `Plan` (D52); ports `Planner`, `Explorer`. Still to come: `Synthesizer` (deterministic trace → flow, #32) and the `SynthesisReviewer` port (#30) | Primitives, Flows, Device, Execution |
| Core domain | `Healing` | `CrampetHealing` | `HealProposal` aggregate, triage (`TriageClass`, deterministic checks), `HealPolicy`, patch invariants; ports `Triager`, `Healer`, `ProposalRepository` | Primitives, Flows, Device, Execution |
| Supporting | `Projects` | `CrampetProjects` | `Project` aggregate, `ProjectDescriptor`, `ProjectKind`, `ProjectConfig` (`crampet.yaml`: strict reader and canonical writer), `AppTarget`, `Environment`, `Build`, `ProjectInspector` (iOS/RN/Expo/Flutter/Android/web detection); ports `BuildStrategy`, `SecretProvider`, `ProjectRepository`, `XcodeProjectReader` | Primitives, YAML |
| Supporting | `Device` | `CrampetDevice` | `ElementNode`, `Snapshot` + its agent view and secret redaction (through `SecretRedaction`), `ElementQuery`, `ElementTarget`, `ElementAction`, `ElementFingerprint`, `InteractionTrace`; ports `DeviceLifecycle`, `UIDriver`, `DriverLauncher`; `DeviceSession` (ref allocation, waits, effect checks) | Primitives |
| Published language | `Driver` | `CrampetDriver` | `API/`: `Codable` types of the driver HTTP API, shared with the on-device CrampetDriver (and mirrored by a future Kotlin driver). `Server/`: `DriverRouter`, served through `CrampetHTTP`, linked only by `drivers/ios` | Primitives, HTTP |
| Adapter | `DeviceIOS` | `CrampetDeviceIOS` | `SimctlLifecycle`, `DriverClient` + `XCUITestUIDriver` (the `UIDriver` port), `XCUITestDriverLauncher` (the `DriverLauncher` port), snapshot normalisation, driver build/cache/launch/supervision, Xcode tool helpers, `XcodeBuildStrategy` (the Projects `BuildStrategy` port, D47), `XcodebuildProjectReader` (the Projects `XcodeProjectReader` port: `xcodebuild -list` / `-showBuildSettings`) | Primitives, Projects, Device, Driver, Processes |
| Adapter | `Agents` | `CrampetAgents` | `AgentBackend`, `ClaudeCodeCLI` (spawns `claude -p`, parses stream-json), role implementations of the Authoring and Healing ports (`PlannerAgent`), prompts as resources, output schemas. **Only module that spawns `claude`** | Primitives, Flows, Device, Authoring, Healing, Processes |
| Adapter | `AgentTools` | `CrampetAgentTools` | MCP device tool server (observe/tap/fill/fill_secret/…), guards (ref validity, dangerous labels, budgets), `InteractionTrace` recording. MCP over HTTP (the SDK's stateless transport) on 127.0.0.1 via `CrampetHTTP`, per-session path and bearer token, served in-process; also stdio for `crampet mcp` | Primitives, Device, Projects, HTTP, MCP SDK |
| Adapter | `Persistence` | `CrampetPersistence` | `ProjectFolder` (a checkout's `.crampet`: finding it, `crampet.yaml`, creating it), `FlowFiles` (the `FlowRepository` on `.crampet/flows/**`), GRDB repositories implementing `RunRepository` / `ProjectRepository` / `ProposalRepository` over `IndexStore` (`crampet.sqlite`, a rebuildable index: §5.1, D37), flow snapshots (each distinct canonical text once; its id is the version, D23), session folders and evidence (`SessionStore`), NDJSON event logs (`EventLog`, §5.2). Single writer | Primitives, Flows, Device, Execution, Healing, Projects, GRDB |
| Adapter | `Secrets` | `CrampetSecrets` | `EnvironmentFile` (an environment's gitignored `.crampet/env/<name>.env`, import), `EnvSecretProvider` (`SECRET_<NAME>`), `ProjectSecrets` (the two chained, implementing `Projects.SecretProvider`), `ProjectVariables` (`${vars.NAME}`: the env var `NAME`, then the file; D39, D40). Linux-buildable | Primitives, Projects |
| Application | `Engine` | `CrampetEngine` | Use cases, sessions as explicit state machines, orchestration (build → device → run → heal, verification loops), event streams (`AsyncThrowingStream<SessionEntry, Error>`, D51), policies, budgets, composition helpers. Public façade: the `Engine` actor | everything above |
| CLI | `apps/cli` | `crampet` | `init · doctor · inspect · build · run · author · heal · export · mcp · env` (`run`, `author`, `heal`, `export` and `mcp` aren't written yet) | Engine, ArgumentParser |
| App | `apps/macos` | — | SwiftUI app over `Engine`: a composition root (`CrampetMac.xcodeproj`), and its UI in the local `CrampetUI` package (`packages/ui`) (`CrampetDesignSystem`, `CrampetWorkspace`, `CrampetFeatures`: [ADR-0014](adr/0014-macos-ui-package.md)) | Engine, Primitives, the domain modules it shows |

Products: a library per module except `Persistence` and `Secrets`, which only `Engine` links so far (`CrampetEngine`,
`CrampetPrimitives`, `CrampetYAML`, `CrampetProcesses`, `CrampetHTTP`, `CrampetFlows`, `CrampetExecution`,
`CrampetAuthoring`, `CrampetHealing`, `CrampetProjects`, `CrampetDevice`, `CrampetDeviceIOS`, `CrampetDriver`,
`CrampetAgents`, `CrampetAgentTools`), plus the `crampet` executable. The macOS
app links `CrampetEngine` and `CrampetPrimitives` for now. Tests live in `Tests/<Folder>Tests` (target
`Crampet<Folder>Tests`). Fakes that several test targets share live in a non-product target
`Tests/<Folder>TestSupport` (target `Crampet<Folder>TestSupport`, `package` access), e.g. `DeviceTestSupport`'s
`ScreenOnlyDriver`, a partial `UIDriver` fake.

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
- **Ports belong to the context that needs them** (`FlowRepository`, `RunRepository`, `ProjectRepository`, `ProposalRepository`,
  `BuildStrategy`, `SecretProvider`, `XcodeProjectReader`, `DeviceLifecycle`, `UIDriver`, `Planner`, `Explorer`, `SynthesisReviewer`,
  `Triager`, `Healer`). Adapters implement them; `Engine` composes them.
- **Device doesn't know selectors.** `ElementSelector` is a Flows concept. `SelectorMatcher` lives in `Execution` and maps a
  selector onto a Device `Snapshot`; `Device` only knows elements and exact identity queries (`ElementQuery`).
- **Agents doesn't import AgentTools.** `Engine` opens a tool session in `AgentTools` and passes its URL + token to `Agents`.
- `Device.InteractionTrace` is the one trace type, recorded by `AgentTools` and consumed by Authoring (synthesis) and
  Healing (evidence).

External runtime dependencies:

| Dependency | Role | Risk / mitigation |
|---|---|---|
| Xcode (`xcodebuild`, `simctl`, XCTest) | Build app under test, build/launch driver, simulator lifecycle | Standard; `doctor` checks versions; driver rebuilt per Xcode version |
| Claude Code CLI (`claude`) | Agent runtime (authoring, heal, phase 2) | Not needed for deterministic runs. Min version + capability check in `doctor`; stream-json parsing isolated in `ClaudeCodeCLI` |
| Anthropic API key (or Bedrock/Vertex creds), or the user's own Claude login | Auth for Claude Code | API key: Keychain in app, env in CI (`--bare`). Claude login: made once with `claude auth login` in Crampet's `CLAUDE_CONFIG_DIR`; Claude Code keeps the token, Crampet never sees it ([ADR-0012](adr/0012-claude-login-in-crampets-config-dir.md)) |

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
  A->>C: spawn --bare -p … --mcp-config … --output-format stream-json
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
  crampet.sqlite                          # index: projects, runs, results, flow versions (§5.1); later proposals, costs
  settings.json                           # this machine's settings, read by the app and the CLI: the `claude` path so far
  driver/<crampet-version>/<xcode-build>/<source-hash>/   # CrampetDriver built from sources (.xctestrun) cache (D55); installs ship it built
  builds/<projectId>/<checkout>/          # the app's DerivedData, kept per checkout for incremental builds (D47)
  builds/<projectId>/<checkout>.apps/     # the copies of the built app that builds hand out, a day each (D48)
  projects/<projectId>/sessions/<sessionId>/
    events.ndjson                         # append-only event log (source of truth for the session)
    trace.json
    artifacts/                            # screenshots, snapshots (json, an element per line: D65), video.mp4, device logs, claude transcript
      <flow-id>/                          # a run's evidence (D30; RunResult.evidenceFiles): <flow-id>@2 for a retry
        001-s1.snapshot.json              # every step, in run order (D26)
        001-s1.png                        # with evidence: { screenshots: every-step }
        004-s1~s3.snapshot.json           # step s3 of the flow that step s1 called
        divergence.snapshot.json          # where it stopped
        divergence.png
        crash.ips
```
In CI, `--artifacts-dir <dir>` redirects session directories into the workspace for upload: `<dir>/<sessionId>/` (§5.2).

Rules:
- Only Engine writes to SQLite, through `Persistence`'s repositories. The app and the CLI are separate processes that may
  write at the same time: the store runs in WAL mode with a busy timeout (D37).
- A checkout's `.crampet` folder is `ProjectFolder`'s (Persistence): it finds the nearest one, as git finds a
  repository, with symbolic links resolved so one checkout has one root; reads and creates `crampet.yaml`; and hands
  out the checkout's `FlowFiles`. `env/` and `.gitignore` are `EnvironmentFile`'s (Secrets).
- Flow files on disk are the source of truth for flow *content*. `FlowFiles` implements `FlowRepository` on them
  directly, reading them afresh on every load (D31, D32); SQLite only indexes them and is rebuilt on project open.
- Event logs are the source of truth for session history. `crampet.sqlite` is a rebuildable index of them (D37): every
  row can be rebuilt from `events.ndjson`, so a run's events carry its setup and the canonical text of each flow it runs.
- Repositories (`FlowRepository`, `RunRepository`, `ProjectRepository`, `ProposalRepository`) are ports owned by their
  contexts and implemented in `Persistence`, so a shared/team store can be added later (commercial candidate) without
  touching callers.

### 5.1 The index (`crampet.sqlite`)

`IndexStore` opens the file (a GRDB `DatabasePool`; `IndexStore.inMemory()` for tests) and applies the versioned
migrations in `IndexStore+Schema.swift`, written with GRDB's schema DSL; a shipped migration is never edited, a new one
is added. Each table has a GRDB record in `IndexRecords.swift` (`Codable`, private to Persistence, mapped to the domain
types, which know nothing of GRDB). `SQLiteProjectRepository` and `SQLiteRunRepository` implement the
`ProjectRepository` (Projects) and `RunRepository` (Execution) ports with GRDB's query interface.

| Table | Row | Columns |
|---|---|---|
| `projects` | a project this machine has opened (D36) | `id` (`ProjectID`, from `crampet.yaml`), `root` (last seen), `seen_at` |
| `flow_snapshots` | a distinct canonical flow text (D23) | `id` (`FlowSnapshotID`: the version), `text`, `text_key` (FNV-1a of the text: only narrows the lookup, texts are compared whole); the `flow_snapshot_once` trigger refuses a text that's already stored |
| `runs` | a run (`Run`) | `id` (`RunID`), `project_id`, `session_id` (its folder under `sessions/`), `status` (`running`, `completed`, `error`, `cancelled`), `started_at`, `finished_at`; the setup: `platform`, `device_name`, `os_name`, `os_version`, `locale`, `build` (the app's fingerprint, D47), `git_commit` and `git_dirty` (both or neither), `started_by` (`cli`, `app`, `ci`), `environment`, `heal_mode` (`off`, `propose`, `auto`) |
| `run_results` | one flow's result in a run | `run_id`, `position` (order in the run), `flow_id`, `flow_snapshot_id` (the version that ran), `status`, `duration_ms`, `finished_at`, `stopped_at` (step path), `error_code`, `error_message`, `error_hint` |
| `called_flows` | a flow the result called with `runFlow` | `run_result_id`, `flow_id`, `flow_snapshot_id` |
| `step_results` | one step of a result | `run_result_id`, `position`, `path`, `flow_id`, `status`, `duration_ms`, `warnings` (JSON), `error_code`, `error_message`, `error_hint` |

- Evidence (snapshots, screenshots, crash reports) isn't in the index: it's in the session's `artifacts/` folder, named
  by D30, and found from `runs.session_id`, the flow id and the step path.
- Names follow Postgres conventions: plural snake_case tables, snake_case columns, foreign keys `<table in the
  singular>_id`; the records convert their camelCase properties (`runResultID` ↔ `run_result_id`). Ids from the domain
  are text; dates are seconds since Foundation's reference date (2001-01-01 UTC) as `REAL`, which round-trips a `Date`
  exactly; durations are whole milliseconds (what `append` returns is already rounded); step paths are step ids joined
  by `/`, empty for preconditions.
- Every column that points at a table of the index is a foreign key (SQLite enforces them). `flow_id` and `session_id`
  aren't: flows are files, and history keeps the results of a flow that was renamed or deleted; a session is a folder
  (`SessionID` is always a UUID), and has no table: a run's row names its session (D51).
- GRDB begins every write transaction `IMMEDIATE`, so a writer takes the lock before it reads and waits out another
  process's write (busy timeout) instead of failing on a lock upgrade.
- A finished run is immutable: appending to it or finishing it again is `INVALID_ARGS`, and so is inserting a run whose
  status and finish time disagree. SQLite and decoding errors are `STORAGE_FAILED`.
- A run's results are read with their steps and called flows prefetched (one query per table). The last green result
  of a flow is `history(of:in:status: .passed, limit: 1)`; whether the flow changed since is a comparison of
  `flowSnapshotId`s (or of canonical texts, across machines).

### 5.2 Session folders and event logs

`SessionStore` places a session's folder: `projects/<projectId>/sessions/<sessionId>/` under the store's location
(`SessionStore(location:)`), or `<dir>/<sessionId>/` for `--artifacts-dir` (`SessionStore(redirectedTo:)`). A
`SessionFolder` names `events.ndjson` and `artifacts/`; nothing is created until it's written to.

- **Evidence.** `SessionFolder.write(_:)` writes a run's `RunResult.evidenceFiles` into `artifacts/` under their D30
  names: snapshots as JSON (pretty-printed, sorted keys, times as in the event log), screenshots as they are, crash reports copied. Writing a file
  again replaces it. A path that would leave `artifacts/` is `INVALID_ARGS`; I/O errors are `STORAGE_FAILED`. Snapshots
  arrive redacted from the runner (D26, `Snapshot.redactingSecrets`).
- **Event log.** `EventLog<Event: LoggedEvent>` is an actor, the session's one writer. Each line is an entry (D42):
  ```
  {"seq":2,"at":"2026-10-14T09:12:00Z","event":{"runFlowStarted":{"flowID":"auth.sign-in-open-settings"}}}
  ```
  `seq` counts from 1 and is the line number. The log writes the envelope itself, so its keys stay in this order (the
  number first, the long event last); the event's keys are sorted, so an entry is always the same line. `at` and the
  event's own times are ISO-8601 in UTC, to the second (Foundation's `.iso8601`). `append(_:at:)` returns the entry decoded from its line, so
  what Engine streams live is what a replay reads, times included; Engine records those times in the index, so a
  rebuilt index matches (D37).
- **Redaction (D43, boundary 7).** `LoggedEvent` is `Codable & Sendable` with `redactingSecrets(_:) -> Self`. The log
  is opened with the session's secret values (`EventLog(at:redacting:)`) and redacts every event before encoding it,
  so `${secrets.NAME}` is all that reaches the file. The event decides which of its strings are free text.
  The driver's output, `artifacts/driver.log`, is redacted with the same values line by line as it's written
  (`ProcessRunning.start(_:output:redacting:)`): XCTest logs every text it types (`Type '…' into Application`), and
  CI uploads the session's folder (#128).
- **Owner lock.** `session.lock` sits beside the log. The session's writer holds an exclusive `flock` on it (opened
  `O_CLOEXEC`, taken before the log is opened, released after the terminal event and the index are written), and the
  kernel drops it if the process dies. A reader probes with a shared, non-blocking one: refused means the writer is
  alive, granted means it is gone ([ADR-0016](adr/0016-session-lock-for-orphaned-sessions.md)). Engine reports a
  session with a free lock and no terminal entry as `abandoned`; it never appends to someone else's log.
- **Crashes.** A line is written in one call. A crash can leave a torn last line, without its newline:
  `EventLog.entries(at:from:)` skips it, and opening the log again cuts it off and numbers on from the last whole line.
  A failed write is truncated away, so a later append never follows a partial line. Lines aren't synced one by one (a
  process crash loses nothing written; a power cut may lose the last few); `close()` syncs.
- **Reading.** `EventLog.entries(at:from:)` returns the entries from number `from` on; the lines before aren't decoded.
  A whole line that isn't the entry its position says (edited, out of place) is `STORAGE_FAILED`, as is a missing log.
  Engine's `events(session, from:)` replays these, then follows the live stream.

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
  pipeline sets: `NAME=…` for a variable, `SECRET_NAME=…` for a secret. `EnvironmentFile` (in `Secrets`) reads it,
  refusing a name the environment doesn't declare; Crampet writes it owner-only (0600) and adds `env/*.env` to
  `.crampet/.gitignore`. `EnvironmentFile.importValues(from:)` merges another dotenv file into it (a pipeline's env
  file, a teammate's copy). Engine's `importEnvironment(from:into:project:)` and `values(of:project:)` surface it, as
  `crampet env import|list` ([08 §4](08-interfaces.md#4-cli-crampet)) and, later, the app's variables editor.
- A run looks in two places, in order; an empty env var counts as unset (a pipeline expands a value it doesn't have
  to ""):
  1. The process environment: how CI passes them, and a one-off override locally. `ProjectSecrets` reads
     `SECRET_<NAME>` (the prefix is the allow-list); `ProjectVariables` reads `NAME`, only for a declared variable,
     so a flow can't read the runner's other env vars into logs (a CI token).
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
- Device roles get **only** Crampet MCP tools. Built-in Claude Code tools are denied, and `claude` runs in an empty scratch directory with `--bare`.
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

- `ProjectInspector` returns a `ProjectDescriptor` with a `kind` and per-platform `AppTarget`s. Unsupported kinds are reported, not treated as errors. It reads the file tree itself; what only the platform's tools know (an Xcode container's schemes and apps) comes through a port (`XcodeProjectReader`, in `DeviceIOS`), so an Android inspector adds a port and an adapter, not a dependency of `Projects`.
- `BuildStrategy` (a `Projects` port) is chosen per target (`XcodeBuildStrategy` adapter now; `GradleStrategy`, `ExpoStrategy` later). `Engine.Adapters` keeps each platform's build strategy, lifecycle and driver launcher, and a run takes its platform from the project's target (#166).
- `DevicePort` (the `Device` context's `DeviceLifecycle` + `UIDriver` ports) is platform-neutral; what a platform can't do throws `UNSUPPORTED`, and `DeviceCapabilities` flags come with Android (D19). `ElementNode` normalises iOS and Android attributes. A future `DeviceAndroid` adapter sits next to `DeviceIOS`.
- The driver HTTP API is platform-neutral, so a future Kotlin driver implements the same `/v1` endpoints and the host client is reused.
- The Flow IR has per-platform selector overrides and `when: { platform }`. A flow's intents can be re-synthesised per platform ("author once, synthesise per platform").
- `Primitives`, `Driver` and the domain contexts stay Linux-buildable by construction (no adapters, no Apple-only frameworks), because Android CI is cheaper on Linux. Engine, and with it the CLI, doesn't yet: it imports `DeviceIOS` (CryptoKit, Xcode tools). Building it on Linux, with `DeviceIOS` on macOS only, is #170.

Details: [05-device-layer](05-device-layer.md).
