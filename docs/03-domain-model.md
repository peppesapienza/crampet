# 03 — Domain model

> **Map** (read a section, not the file)
> - Context map, aggregates and invariants, primitives
> - Types per context: Projects (inspection, `crampet.yaml`), Flows, Device, Execution, Authoring, Healing, Sessions
> - State machines: authoring session, run session, heal session

Swift sketches, grouped by bounded context ([ADR-0010](adr/0010-ddd-bounded-contexts.md)). The types in the code are
authoritative once they exist; update this doc when they diverge. All types are `Codable, Sendable, Hashable` unless noted.

## Context map

| Context | Kind | Folder / module | Key types | Details |
|---|---|---|---|---|
| Primitives | Primitives | `Primitives` / `CrampetPrimitives` | typed IDs, `CrampetError`, `Platform`, `ArtifactRef`, `Cost`, `Role`, `Permission`, geometry | below |
| Projects | Supporting | `Projects` / `CrampetProjects` | **`Project`**, `ProjectDescriptor`, `ProjectConfig`, `Build` | below |
| Flows | Core | `Flows` / `CrampetFlows` | **`Flow`**, `Step`, `Step.Action`, `ElementSelector`, `Template`, `FlowPatch`, `FlowDiff` | [04-flow-format](04-flow-format.md) |
| Device | Supporting | `Device` / `CrampetDevice` | `ElementNode`, `Snapshot`, `InteractionTrace`, `DeviceSession` | below, [05-device-layer](05-device-layer.md) |
| Execution | Core | `Execution` / `CrampetExecution` | **`Run`**, `RunResult`, `Divergence`, `Runner`, `SelectorMatcher` | below |
| Authoring | Core | `Authoring` / `CrampetAuthoring` | `AuthoringSession`, `Plan` (`Synthesizer`: #32, not written yet) | below, [06-agents](06-agents.md) |
| Healing | Core | `Healing` / `CrampetHealing` | **`HealProposal`**, `TriageClass`, `HealPolicy`, `HealSession` | below, [07-healing](07-healing.md) |

Aggregates in bold. Dependencies and the dependency rule: [02-architecture §2.1](02-architecture.md#21-context-map--dependency-rule).

## Aggregates & invariants

| Aggregate | Context | Invariants |
|---|---|---|
| `Flow` | Flows | Step ids are unique within the flow and stable (patches address ids, not indices). Every step has an intent and exactly one action. No computed version: two flows are the same version when their canonical text is equal (D23). |
| `Run` | Execution | Pinned to one setup (device, OS, locale, build, commit) and, per result, to the snapshots of every flow that ran (D23). Results are appended as flows finish; a finished run is immutable. |
| `HealProposal` | Healing | The patch never touches `locked` or assertion steps and never reduces the assertion count; size is bounded. It applies only to its base flow: the current flow's canonical text equals `baseFlow` (otherwise `superseded`). |
| `Project` | Projects | One checkout of the project: its root and the `.crampet/crampet.yaml` parsed from it. `id` comes from `crampet.yaml` (`project.id`, D36), not from the root path, so every clone and worktree shares it; Engine's use cases take the `Project`, not the id (D45). Its descriptor isn't part of it: inspecting is a separate call, and `supported` is true only for `.iosNative` in v1. |

## Primitives

```swift
// Typed IDs: thin wrappers, never raw strings across context boundaries.
struct ProjectID, FlowID, FlowSnapshotID, RunID, SessionID, BuildID, ProposalID /* … */

enum Platform: String { case ios, android, web }
struct ArtifactRef                  // a file in a session's artifacts directory (screenshot, snapshot json, video…)
struct Cost                         // USD, tokens, turns, wall-clock
struct CrampetError { let code: Code; let message: String; let hint: String? }  // closed Code enum

struct Point, Size, Rect             // plain points, shared by the driver wire format and the domain
extension Duration { var milliseconds: Int }  // how wire formats and flow files spell a duration

// UI vocabulary shared by Device (snapshots, lifecycle) and Flows (selectors, preconditions), D18.
enum Role: String { case button, textField, cell, tab, staticText /* … D6 */ }
enum Permission: String { case camera, location, notifications, photos /* … */ }
```

## Projects

```swift
enum ProjectKind: String { case iosNative, reactNative, expo, flutter, androidNative, web, unknown }

struct Project {                    // aggregate: one checkout; opening one only reads its config (D45)
  let root: URL                     // the folder holding .crampet/
  let config: ProjectConfig         // parsed .crampet/crampet.yaml, as it was opened
  var id: ProjectID { config.id }   // project.id: same on every clone, worktree, machine and CI (D36)
}                                   // what the folder holds (xcodebuild, seconds) is ProjectInspector's separate answer

struct ProjectDescriptor {          // produced by ProjectInspector; not Codable (yet)
  let kind: ProjectKind
  var supported: Bool               // kind.isSupported; v1: only .iosNative
  let evidence: [String]            // "found `ios/App.xcworkspace`", "`package.json` depends on react-native"
  let targets: [AppTarget]          // every app every scheme builds; empty unless supported
  func checkSupported() throws      // PROJECT_UNSUPPORTED: an unsupported kind, or no scheme builds an iOS app
}

enum AppTarget {
  case ios(ProjectConfig.IOSTarget) // container (xcodeproj | xcworkspace), scheme, configuration, bundleID
  // future: case android(AndroidTarget): gradle module, variant, applicationId
}

struct ProjectInspector {           // inspect(root) async throws -> ProjectDescriptor; rules below
  init(xcode: some XcodeProjectReader)
}

struct ProjectConfig {              // .crampet/crampet.yaml, below; every section but project and targets has defaults
  let id: ProjectID                   // project.id: the UUID crampet init writes (D36), required
  let targets: Targets                // per platform; v1: ios (IOSTarget: project|workspace, scheme, configuration, bundleID)
  let device: Device                  // locale (en_US, D29) + per platform: ios model, os
  let environments: [String: Environment]  // per environment: the vars and secrets names its flows read (D40)
  let defaults: Defaults              // timeout (10 s, D14), verificationRuns (3)
  let interruptions: [Interruption]   // the project's own OS noise (D15): title, buttons?, press
  let evidence: Evidence              // screenshots: divergence | every-step (D26)
  let healing: Healing                // mode (propose, Q5), autoApply (07-healing)
  let agents: Agents                  // per AgentRole: agent, model, budget (operator and healer, Q10); a default agent
  let dangerousLabels: [String]
}
// Sections consumed by other contexts are plain settings here; Engine maps them to the owning context's types
// (Defaults/Interruption/Evidence → Execution.Runner.Configuration, Device → Device.DeviceSpec,
// Healing → Healing.HealPolicy, Agents → Agents roles).

struct Environment {                // ProjectConfig.Environment: names only, never values (D35, D40)
  let vars: [String]                // ${vars.NAME} it gives: an allow-list of env vars and file entries
  let secrets: [String]             // ${secrets.NAME} its flows need; agents see only these
}
// ProjectConfig.environment(named:) is what `--env` selects: only a declared environment (D41). The values are in
// env vars (NAME, SECRET_NAME) and the gitignored .crampet/env/<name>.env, read by the Secrets adapter.

struct Build { let target: AppTarget; let fingerprint: String; let artifact: URL; let createdAt: Date }  // fingerprint: hash of the built app (D47)

// Ports
protocol BuildStrategy: Sendable {                                                                // DeviceIOS: XcodeBuildStrategy; Gradle later
  func build(_ target: AppTarget, of project: ProjectID, at root: URL, force: Bool) async throws -> Build  // incremental; force: clean
}
protocol XcodeProjectReader: Sendable {                                                           // DeviceIOS: xcodebuild
  func schemes(in container: ProjectConfig.IOSTarget.Container, root: URL) async throws -> [String]
  func apps(of scheme: String, in container: ProjectConfig.IOSTarget.Container, root: URL) async throws -> [XcodeApp]
}
struct XcodeApp { let target: String; let bundleID: String; let configuration: String }          // the scheme's Run configuration
protocol SecretProvider: Sendable { func secret(_ name: String) async throws -> String }            // Secrets: SECRET_NAME, then .crampet/env/<name>.env (D39, D40)
struct KnownProject { let id: ProjectID; let root: URL; let seenAt: Date }                          // where it was last opened
protocol ProjectRepository: Sendable {                                                              // Persistence (index)
  func record(_ project: ProjectID, root: URL, at date: Date) async throws
  func projects() async throws -> [KnownProject]                                                    // most recently seen first
}
```

### Inspection

`ProjectInspector.inspect(root)` tells the kind from the files, then asks `XcodeProjectReader` about a native iOS app:

- **Markers at the root**, cross-platform stacks first, because they generate Xcode projects of their own:
  `pubspec.yaml` with `sdk: flutter` → `flutter`; `package.json` depending on `expo` → `expo`, on `react-native` →
  `reactNative`, on `@capacitor/core`, `@capacitor/ios` or `cordova-ios` → `web` (a web app in a native shell).
- **Otherwise an Xcode container** → `iosNative`: `.xcodeproj` and `.xcworkspace` folders in the root and up to two
  folders down (`ios/`, `apps/ios/`, `App.iOS/`), nearest first. Hidden folders and dependency or build folders
  (`node_modules`, `Pods`, `Carthage`, `DerivedData`, `build`, `vendor`) are skipped. Every standalone workspace is
  read, and every project without a workspace in its own folder (CocoaPods and multi-project apps build through the
  workspace next to the project; an unrelated workspace elsewhere doesn't hide the app's project).
- **Otherwise** a root Gradle file (`settings.gradle(.kts)`, `build.gradle(.kts)`) → `androidNative`; a `package.json`
  → `web`; anything else, including a `Package.swift` alone, → `unknown`.
- For `iosNative`, every scheme of every container is asked for its apps: `com.apple.product-type.application`
  targets whose `SUPPORTED_PLATFORMS` include the simulator, with their bundle id and the configuration of the scheme's
  Run action. Each is an `AppTarget`; `crampet init` writes one (`ProjectDescriptor.target(scheme:bundleID:)`, D49)
  and `BuildStrategy` builds it. The same scheme building the same app from two containers (two workspaces holding
  one project) is one target.
- Asking about the schemes has a time limit, 10 minutes by default (`TIMEOUT`): each scheme costs an `xcodebuild`
  call, and the first may resolve Swift packages.
- Errors from the reader (no Xcode: `TOOLCHAIN_MISSING`; a project `xcodebuild` can't load: `PROCESS_FAILED`) are
  thrown; an unsupported kind is not.

### `crampet.yaml`

`ProjectConfig(yaml:)` reads it strictly, like flow files (D17, through the shared `YAML` module,
[ADR-0013](adr/0013-shared-yaml-module.md)): unknown keys, unknown keywords and values of the wrong kind are
`CONFIG_INVALID` errors with the file, line and column (``crampet.yaml:9:1: Unknown key `timeout` in the config``).
`config.yaml` writes it canonically: fixed key order, defaults left out (as D22 for flows), comments not kept (O4).
Platforms other than iOS (`targets.android`, `device.web`…) are refused as not supported yet.

Every key, with its default where it has one:

```yaml
crampet: 0                        # required; the format version, unstable while 0 (D17)
project:
  id: 3F2504E0-4F89-41D3-9A0C-0305E82C3301    # required; a UUID `crampet init` writes, committed (D36)
targets:                          # required, at least one platform
  ios:
    project: App.xcodeproj        # exactly one of project | workspace; paths from the repository root
    scheme: App
    configuration: Debug          # default Debug
    bundleId: com.example.app
device:
  locale: en_US                   # default en_US, for every platform (D29); `crampet run --locale` overrides it
  ios: { model: iPhone 17, os: "27" }   # os optional: the newest installed; a run creates a missing simulator (D66)
environments:                     # names for `--env`; each lists the names its flows read (D35, D40)
  staging:                        # values: env vars, then the gitignored .crampet/env/staging.env
    vars: [TEST_USER_EMAIL]       # ${vars.…}: env var NAME or NAME=… in the file
    secrets: [TEST_USER_PASSWORD] # ${secrets.…}: env var SECRET_NAME or SECRET_NAME=… in the file
defaults:
  timeoutMs: 10000                # a step's wait when it has no timeoutMs (D14)
  verificationRuns: 3             # clean runs that make a flow golden or verify a heal
interruptions:                    # default none; matched exactly, in the device's language (D15)
  - title: "Enjoying App?"
    buttons: ["Not Now", "Rate"]  # optional: the prompt's buttons, exactly, in order; must include press
    press: "Not Now"
evidence:
  screenshots: divergence         # divergence | every-step (D26)
healing:                          # docs/07-healing.md, Heal policy
  mode: propose                   # off | propose | auto (Q5)
  autoApply:                      # only for mode: auto
    maxOps: 2
    allowedOps: [selector, fallback, waitFor]   # also override, optionalStep, insertSteps, scroll
    minConfidence: 0.9
agents:                           # planner | operator | synthesizer | triage | healer (D38)
  default:
    agent: claude                 # the agent a role runs on unless it names one (#197); claude only until #198
  operator:
    agent: claude                 # default: agents.default.agent
    model: sonnet                 # default: the role's alias (D8, D12); a full id pins it
    budget: { maxTurns: 80, maxUsd: 5, maxMinutes: 20 }    # the authoring session's (Q10)
  healer:
    budget: { maxTurns: 40, maxUsd: 2, maxMinutes: 10 }    # the heal session's (Q10)
dangerousLabels: []               # agents ask before tapping these (06-agents)
```

- `agent` names the coding agent (`claude` until Codex, #198); `model` names that agent's models, so the app clears it
  when a role's agent changes. The app's Agents screen writes this section, rewriting the file in canonical form (O4).
- A budget may set only some limits; the others keep the role's defaults. Only the operator and the healer have
  budgets: the other roles are single calls, and a `budget` on them is an error.
- Values that must match the app (interruption titles and buttons, dangerous labels) are written double-quoted.
- `Engine` turns the sections into other contexts' inputs: `Runner.Configuration(config)` (default timeout,
  interruptions, screenshots) and `DeviceSpec(iOS:)` (model, os, locale; a locale or OS version that isn't one is
  `CONFIG_INVALID` there, without a line, since `Projects` doesn't know `Device`'s types).

## Flows

Flow IR types (`Flow`, `Step`, `Step.Action`, `ElementSelector` + grades, `Template`, `FlowPatch`) are specified in
[04-flow-format](04-flow-format.md). They are `Decodable` (from the flow file, strictly) but not `Encodable`: the
canonical writer writes them. The context also owns the YAML codec, the canonical writer, the Maestro exporter,
`FlowLibrary` (a project's flows, checked as a set: unique ids, every `runFlow` resolves; D32), `FlowSummary` (a
flow's header without its steps: id, name, intent, tags, environments, file path; `FlowLibrary.summaries`) and the
`FlowRepository` port (`library()`, `save(_:)`; implemented by `FlowFiles` in `Persistence`). See
[04 The project's flows](04-flow-format.md#the-projects-flows).

## Device (platform-neutral)

```swift
// Not built (D19): DeviceCapabilities, an OptionSet of what a platform supports (hardwareBack,
// clearStateInPlace, biometrics, push…), arrives with Android. Until then a port throws UNSUPPORTED
// for what its platform can't do (`pressButton(.back)` on iOS).

struct ElementNode {                // produced by the platform adapter's normalisation (DeviceIOS/Normalization)
  let ref: ElementRef               // "e12", valid only for snapshot generation `generation`
  let role: Role                    // button, textField, secureTextField, cell, tab, switch, staticText, image, …
  let nativeType: String            // the driver's raw type ("toolbarButton", "android.widget.Button"); opaque to
                                    // the domain, only echoed into ElementQuery so the driver re-finds the exact type
  let identifier: String?           // iOS accessibilityIdentifier | Android resource-id / Compose testTag
  let label: String?                // accessible name (D64): iOS label | Android content-desc, else text
  let text: String?                 // what static text shows (D64): iOS title/label | Android text
  let value: String?
  let placeholder: String?
  let frame: Rect                   // Primitives geometry: points, screen coordinates
  let traits: ElementNode.Traits                // enabled, selected, focused, scrollable, goesBack: the navigation bar's back button (hittable is decided by the driver at action time; on/off is `value`)
  let children: [ElementNode]
}

struct Snapshot {                   // + agentView(): the compact text tree agents see (05-device-layer §4)
  let generation: Int; let appID: String; let root: ElementNode
  let system: [ElementNode]         // alerts, permission prompts, keyboard
  let screen: Size; let takenAt: Date
}                                   // screenshot: ArtifactRef? comes with DeviceSession (M1)

struct ElementFingerprint {         // captured at action time; basis for selector synthesis (05 §1.2, D33)
  let role: Role; let identifier: String?; let label: String?; let text: String?; let value: String?
  let frame: Rect                   // exact, as captured
  let isSystem: Bool
  let ancestry: [Ancestor]          // nearest first, below the application; for childOf/containsChild
}                                   // equal ⇔ the same element on an unchanged screen; no ambiguity counts

struct InteractionTrace {           // append-only; recorded by AgentTools, read by Authoring and Healing
  var entries: [Entry]
  enum Entry {
    case observe(at: Date, snapshot: ArtifactRef, screenshot: ArtifactRef?)
    case action(at: Date, tool: String, input: JSONValue, target: ElementFingerprint?, result: ActionResult)
    case stepBoundary(at: Date, intent: String)        // Operator declares "step done"
    case note(at: Date, text: String)                  // narration shown in UI
    case user(at: Date, text: String)                  // human feedback / answers
  }
}
```

`ElementQuery`, `ElementTarget`, `ElementAction`, the `DeviceLifecycle` / `UIDriver` ports and `DeviceSession` are in
[05-device-layer §1](device-layer/interfaces.md#1-interfaces).

## Execution

```swift
struct Run {                        // aggregate: one execution of a flow selection against one build
  let id: RunID; let projectID: ProjectID; let sessionID: SessionID   // its session folder holds events + evidence
  let setup: Setup                  // platform, device name, OS, locale; build fingerprint?; revision (commit, dirty)?;
                                    // trigger (cli, app, ci); environment?; heal mode (off, propose, auto) (D37)
  let startedAt: Date; let status: Status; let finishedAt: Date?     // running, completed, error, cancelled
}                                   // its results are recorded through RunRepository as flows finish

struct RunResult {                  // one flow's run (Execution); Engine adds the run, build and flow snapshot (D23)
  let flowID: FlowID
  let status: Status                // passed; failed (the app isn't as a step expects); error (the run couldn't go on)
  let duration: Duration
  let steps: [StepResult]           // nested runFlow steps too, by StepPath ("s1/s3")
  let divergence: Divergence?
}

struct StepResult {
  let path: StepPath; let flowID: FlowID
  let status: Status                // passed, failed, skipped (an optional step whose element didn't show)
  let duration: Duration
  let warnings: [Warning]           // selectorDrift(fallback:), noEffect, interruption(alert, pressed:)
  let error: CrampetError?
  let snapshot: Snapshot?           // every step (D26), secrets redacted (Snapshot.redactingSecrets); nil for a runFlow step
  let screenshot: Data?             // with `evidence: { screenshots: every-step }` (D26)
}

struct Divergence {                 // where a run stopped, for triage and healing
  let path: StepPath; let flowID: FlowID
  let intent: String                // the step's, or the flow's for its preconditions
  let error: CrampetError
  let snapshot: Snapshot?; let screenshot: Data?   // Persistence stores them as artifacts
  let appState: AppState?
  let crash: CrashReport?           // when the app wasn't running and a report was written
}

struct SelectorMatcher {            // Flows.ElementSelector × Device.Snapshot → ElementNode; ranking, relational keys, ambiguity
  enum Match { case one(ElementNode), none, ambiguous([ElementNode]) }   // a result, not an error: the runner polls (D14)
  func match(_ selector: ElementSelector, in snapshot: Snapshot) throws -> Match
  func match(_ target: Step.Target, in snapshot: Snapshot) throws -> (match: Match, source: Source)  // .selector | .fallback(i): drift
}
struct Runner {                     // deterministic: no LLM. DeviceSession + SelectorMatcher + DeviceLifecycle
  init(app: AppUnderTest, device: DeviceID, lifecycle: some DeviceLifecycle, flows: some FlowSource,
       configuration: Configuration)   // default timeout, interruptions, screenshots
  func run(_ flow: Flow, on session: DeviceSession, variables: Variables, events: (RunEvent) -> Void)
    async throws -> RunResult       // Engine builds the session (and its settle/poll tuning); healing reuses it
}
struct RecordedResult {             // a RunResult as history keeps it: no evidence (that's in the D30 files)
  let runID: RunID; let flowID: FlowID
  let version: FlowSnapshotID       // the canonical text that ran (D23)
  let calledVersions: [FlowID: FlowSnapshotID]   // and of every flow it called (D37)
  let status: RunResult.Status; let duration: Duration; let finishedAt: Date
  let stoppedAt: StepPath?; let error: CrampetError?
  let steps: [RecordedStep]         // path, flowID, status, duration, warnings, error
}

protocol RunRepository: Sendable {  // Persistence: crampet.sqlite, a rebuildable index (D37); only Engine writes
  func insert(_ run: Run) async throws
  func append(_ result: RunResult, flows: [FlowID: String], finishedAt: Date, to run: RunID)  // canonical text of
    async throws -> RecordedResult                                                          // every flow that ran
  func finish(_ run: RunID, status: Run.Status, at date: Date) async throws
  func run(_ id: RunID) async throws -> Run?
  func results(in run: RunID) async throws -> [RecordedResult]
  func runs(in project: ProjectID, limit: Int) async throws -> [Run]                     // newest first
  func history(of flow: FlowID, in project: ProjectID, status: RunResult.Status?, limit: Int)
    async throws -> [RecordedResult]                                                     // last green: .passed, 1
  func flowText(_ snapshot: FlowSnapshotID) async throws -> String?
}
```

## Authoring

```swift
struct Plan {                       // invariants checked by init: ≥1 intent, no blanks, no duplicates but intents
  let intents: [String]; let reusedFlows: [FlowID]; let vars: [String]; let secrets: [String]
  let openQuestions: [Question]     // Question { text; answer? }: answered in plan review
  var unansweredQuestions: [Question]                // approval waits until it's empty
}

struct AuthoringSession {           // state machine below (D50); value type, Engine holds it
  let id: SessionID; let projectID: ProjectID; let intent: String
  let flows: Set<FlowID>            // the project's flows at the start: what a plan may reuse
  let maxSynthesisAttempts: Int     // default 3
  private(set) var state: State; plan: Plan?; question: String?; report: ExplorationReport?
  private(set) var draft: Flow?; synthesisAttempts: Int; error: CrampetError?; savedFlow: FlowID?
  static func start(id:projectID:intent:flows:maxSynthesisAttempts:) throws -> (session: Self, events: [AuthoringEvent])
  mutating func handle(_ input: Input) throws -> [AuthoringEvent]   // pure; throws INVALID_ARGS, changes nothing
}                                   // the InteractionTrace isn't held: AgentTools records it in the session folder

struct Synthesizer {                // not written yet (#32). Deterministic, no LLM: trace → flow draft (see 06-agents §1)
  func synthesize(_ trace: InteractionTrace, plan: Plan) throws -> Flow
}

// Ports, implemented by Agents
protocol Planner { func plan(_ request: PlanRequest) async throws -> Plan }   // intent, flows, vars and secrets names, revision: (plan, feedback)?
protocol Explorer {                 // one agent conversation per session, resumed turn by turn
  func explore(_ turn: ExplorationTurn, in session: SessionID) async throws -> ExplorationOutcome
}
enum ExplorationTurn { case start(Plan), answer(String), feedback(String) }
enum ExplorationOutcome { case finished(ExplorationReport), asked(question: String) }  // finish / ask_user
struct ExplorationReport { let summary: String; let proposedAssertions: [String] }
protocol SynthesisReviewer { func review(_ draft: Flow, trace: InteractionTrace) async throws -> FlowPatch }  // with #30
```

## Healing

```swift
enum TriageClass { case drift, regression, flaky, environment, unknown }

struct HealProposal {               // aggregate
  let id: ProposalID; let runID: RunID; let flowID: FlowID
  let baseFlow: String              // canonical text of the flow it patches; superseded when the current one differs (D23)
  let triage: (class: TriageClass, confidence: Double, rationale: String)
  let patch: FlowPatch              // addressed by step id; rendered as YAML diff for review
  let evidence: (before: [ArtifactRef], after: [ArtifactRef], video: ArtifactRef?)
  let verification: (runs: Int, passed: Int)
  var status: ProposalStatus        // pending, accepted, rejected, superseded, autoApplied
  let cost: Cost
}
// Invariant (enforced at creation): patch never touches locked or assertion steps, never reduces assertion count.

struct HealPolicy { var mode: HealMode; var autoApply: AutoApplyRules; var verificationRuns: Int; var budget: Budget }  // 07-healing
struct HealSession { let id: SessionID; let runID: RunID; let flowID: FlowID; var state: State }                         // state machine below

// Ports: Triager, Healer (implemented by Agents); ProposalRepository (implemented by Persistence)
```

## Sessions (application layer)

A session is an `Engine` concept: a long-running, event-logged use case with an id, a state machine and a cost. Each
kind wraps its context's model: `AuthoringSession` (Authoring), `Run` (Execution), `HealSession` (Healing), and
code repair (phase 2).

```swift
enum SessionKind { case authoring, run, heal, codeRepair }

struct Session { let id: SessionID; let kind: SessionKind; let projectID: ProjectID; var state: SessionState; var cost: Cost }  // Engine
enum SessionState { case queued, building, preparingDevice, executing, completed, error, cancelled, abandoned /* authoring and heal states come with them */ }
```

## State machines

### Authoring session (Authoring · `AuthoringSession`)
Agreed 2026-10-17 (D50). The session decides and Engine acts: Engine runs the agents, the device and the synthesizer
and feeds their results to `handle`, with the human's replies (`reply`). Each input moves the session and returns
its `AuthoringEvent`s (the facts, then `stateChanged`), or throws `INVALID_ARGS` and leaves it as it was.
```mermaid
stateDiagram-v2
  [*] --> Planning: start(intent)
  Planning --> AwaitingPlanReview: planned(plan)
  AwaitingPlanReview --> AwaitingPlanReview: editPlan(plan)
  AwaitingPlanReview --> Planning: revisePlan(feedback)
  AwaitingPlanReview --> Preparing: approvePlan (no open question unanswered)
  Preparing --> Exploring: prepared (built, device ready, reused flows ran)
  Exploring --> NeedsInput: asked (ask_user / dangerous action refused)
  NeedsInput --> Exploring: answer (claude --resume)
  Exploring --> AwaitingReview: explored (agent calls finish)
  AwaitingReview --> Exploring: rejectRecording(feedback) (claude --resume)
  AwaitingReview --> Synthesizing: approveRecording
  Synthesizing --> Verifying: synthesized(draft)
  Verifying --> Synthesizing: verificationFailed, attempts left
  Verifying --> Failed: verificationFailed, attempts used up
  Verifying --> AwaitingSave: verified (N/N passed)
  AwaitingSave --> Done: saved (written to .crampet/flows)
  Done --> [*]
  Failed --> [*]
  Cancelled --> [*]
```
From every state but the terminal ones (`done`, `failed`, `cancelled`), `fail(error)` (a budget, the build, the
device, an agent) goes to `failed` and `cancel` to `cancelled`; the diagram leaves those edges out.

| From | Input | To | Events before `stateChanged` |
|---|---|---|---|
| (start) | `start(intent)` | planning | `started(intent)` |
| planning | `planned(plan)` (Planner) | awaitingPlanReview | `planProposed(plan)` |
| awaitingPlanReview | `editPlan(plan)` (human) | awaitingPlanReview | `planEdited(plan)` (no state change) |
| awaitingPlanReview | `revisePlan(feedback)` (human) | planning | `planRevisionRequested(feedback)` |
| awaitingPlanReview | `approvePlan` (human) | preparing | `planApproved(plan)` |
| preparing | `prepared` (Engine) | exploring | — |
| exploring | `asked(question)` (Explorer) | needsInput | `questionAsked` |
| needsInput | `answer(text)` (human) | exploring | `questionAnswered` |
| exploring | `explored(report)` (Explorer) | awaitingReview | `explorationFinished(report)` |
| awaitingReview | `rejectRecording(feedback)` (human) | exploring | `recordingRejected(feedback)` |
| awaitingReview | `approveRecording` (human) | synthesizing | `recordingApproved` |
| synthesizing | `synthesized(draft)` | verifying | `draftSynthesized(draft, attempt)` |
| verifying | `verified` | awaitingSave | `verificationPassed` |
| verifying | `verificationFailed(error)` | synthesizing, or failed after `maxSynthesisAttempts` drafts | `verificationFailed(error, attempt)` (+ `failed`) |
| awaitingSave | `saved(flowID)` (Engine) | done | `flowSaved(flowID)` |
| any but terminal | `fail(error)` | failed | `failed(error)` |
| any but terminal | `cancel` | cancelled | — |

The plan is reviewed whole (D52): an edit replaces it, and a plan, the Planner's or the human's, is refused when it
breaks `Plan`'s invariants or reuses a flow the project didn't have when the session started. While it's replanned the
session keeps the old plan, which Engine sends back to the Planner with the feedback (`PlanRequest.Revision`). Feedback,
questions and answers can't be empty. Engine writes the events to the session's log in its own types (#34).

### Run session (Engine, over Execution's `Run`)
```mermaid
stateDiagram-v2
  [*] --> Queued
  Queued --> Building
  Building --> PreparingDevice: built (incremental: quick when up to date)
  Building --> Error: build failed
  PreparingDevice --> Executing: simulator booted, app installed, driver healthy
  PreparingDevice --> Error: device/driver unavailable
  Executing --> Executing: next flow
  Executing --> Completed: all flows done
  Queued --> Cancelled: cancel
  Building --> Cancelled: cancel
  PreparingDevice --> Cancelled: cancel
  Executing --> Cancelled: cancel
  Completed --> [*]
  Error --> [*]
  Cancelled --> [*]
```
Each state is a `SessionState`, logged as a `stateChanged` event ([08 §3](08-interfaces.md#3-engine-public-api-swift-sketch));
a terminal one ends the run, with the `Run.Status` of the same name. The run itself starts (`runStarted`, its row in
the index) between `PreparingDevice` and `Executing`, once its setup is known (D51): a session that ends in `Error`
before that has no run.
Each failed flow spawns a heal session unless the run's heal mode is `off`.

`Abandoned` isn't a transition of the machine: it is what a reader reports for a session in any non-terminal state whose
process died (killed, crashed), so its log never got a terminal event. The writer holds `session.lock` while it can
write; a free lock and a log without a terminal entry mean the writer is gone ([ADR-0016](adr/0016-session-lock-for-orphaned-sessions.md)).
It is derived on every read and never logged, so the log and the index stay as the dead process left them.

### Heal session (Healing · `HealSession`)
```mermaid
stateDiagram-v2
  [*] --> Reproducing: deterministic checks + rerun
  Reproducing --> Flaky: rerun passes
  Reproducing --> EnvironmentIssue: build/device/backend unreachable
  Reproducing --> SuspectedRegression: app crashed
  Reproducing --> Triaging: fails again at same step
  Triaging --> EnvironmentIssue
  Triaging --> SuspectedRegression
  Triaging --> Healing: drift
  Triaging --> NeedsHuman: unknown / low confidence
  Healing --> Verifying: patch drafted + invariants pass
  Healing --> SuspectedRegression: intent unreachable
  Healing --> NeedsHuman: patch violates invariants / too large
  Verifying --> Healing: verification failed (bounded)
  Verifying --> Proposed: N/N passed
  Proposed --> Accepted
  Proposed --> Rejected
  Proposed --> AutoApplied: only if policy mode = auto
  Flaky --> [*]
  EnvironmentIssue --> [*]
  SuspectedRegression --> [*]
  NeedsHuman --> [*]
  Accepted --> [*]
  Rejected --> [*]
  AutoApplied --> [*]
```
