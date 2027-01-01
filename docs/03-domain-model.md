# 03 — Domain model

> **Map** (read a section, not the file)
> - Context map, aggregates and invariants, primitives
> - Per context: Projects (inspection, `crampet.yaml`), Flows, Device, Execution, Authoring, Healing, Sessions
> - State machines: authoring session, run session, heal session

The domain's vocabulary, grouped by bounded context ([ADR-0010](adr/0010-ddd-bounded-contexts.md)): what each
context owns, the invariants its aggregates keep and the state machines its sessions follow. The types are in
`crates/<context>/`, and their doc comments are the reference for fields and signatures.

## Context map

| Context | Kind | Crate | Owns | Details |
|---|---|---|---|---|
| Primitives | Primitives | `primitives` | typed ids, errors, the UI vocabulary shared by Device and Flows, geometry | below |
| Projects | Supporting | `projects` | **`Project`**: a checkout, its `crampet.yaml`, what kind of app it holds, builds | below |
| Flows | Core | `flows` | **`Flow`**: the flow file, its selectors, patches and the project's set of flows | [04-flow-format](04-flow-format.md) |
| Device | Supporting | `device` | a platform-neutral device: elements, snapshots, fingerprints, the device ports | below, [05-device-layer](05-device-layer.md) |
| Execution | Core | `execution` | **`Run`**: deterministic runs, selector matching, results and divergences | below |
| Authoring | Core | `authoring` | the authoring session, its plan, synthesis and the agent ports it drives | below, [06-agents](06-agents.md) |
| Healing | Core | `healing` | **`HealProposal`**: triage, heal policy, the heal session | below, [07-healing](07-healing.md) |

Aggregates in bold. Dependencies and the dependency rule: [02-architecture §2.1](02-architecture.md#21-context-map--dependency-rule).

## Aggregates & invariants

| Aggregate | Context | Invariants |
|---|---|---|
| `Flow` | Flows | Step ids are unique within the flow and stable (patches address ids, not indices). Every step has an intent and exactly one action. No computed version: two flows are the same version when their canonical text is equal (D23). |
| `Run` | Execution | Pinned to one setup (device, OS, locale, build, commit) and, per result, to the snapshots of every flow that ran (D23). Results are appended as flows finish; a finished run is immutable. |
| `HealProposal` | Healing | The patch never touches `locked` or assertion steps and never reduces the assertion count; size is bounded. Each repair applies only to its base flow: the current flow's canonical text equals the base's (otherwise the proposal is `superseded`). |
| `Project` | Projects | One checkout of the project: its root and the `.crampet/crampet.yaml` parsed from it. `id` comes from `crampet.yaml` (`project.id`, D36), not from the root path, so every clone and worktree shares it; Engine's use cases take the `Project`, not the id (D45). Its descriptor isn't part of it: inspecting is a separate call, and `supported` is true only for `iosNative` in v1. |

## Primitives

Value types every context shares (`crates/primitives`). Ids are typed wrappers (`ProjectId`, `FlowId`,
`FlowSnapshotId`, `RunId`, `SessionId`), never raw strings across a context boundary. Errors are `CrampetError`
with a closed code enum (AGENTS.md, Conventions). `Role` and `Permission` are the UI vocabulary Device (snapshots,
lifecycle) and Flows (selectors, preconditions) share (D18); geometry is in plain points, the same in the driver's wire
format and the domain, and a `Duration` is spelt in milliseconds in wire formats and flow files.

## Projects

`crates/projects`. A `Project` is one checkout: its root (the folder holding `.crampet/`) and its config as it was
opened. Opening one only reads the config (D45); what the folder holds is `ProjectInspector`'s separate answer, a
`ProjectDescriptor`: the kind, the evidence for it and every app target its schemes build (empty unless supported).
`check_supported` fails with `PROJECT_UNSUPPORTED` for an unsupported kind, or when no scheme builds an iOS app.

- **Config.** `ProjectConfig` is the decoded `crampet.yaml` (below). Sections other contexts consume are plain settings
  here, and Engine maps them to the owner's types (`crates/engine/src/contexts.rs`): defaults, interruptions and
  evidence to the runner's configuration, `device` to a `DeviceSpec`, `healing` to the heal policy, `agents` to the
  agent roles.
- **Environments** hold names only, never values (D35, D40). `--env` selects only a declared environment (D41); the
  values are in env vars and the gitignored `.crampet/env/<name>.env`, read by the `secrets` adapter (D39).
- **Builds.** A `Build`'s fingerprint is a hash of the built app (D47): runs record it to tell whether the app under
  test changed. `BuildStrategy` builds incrementally, and `force` builds clean.
- **Ports** owned here: `BuildStrategy` (`device-ios`'s `xcodebuild`; Gradle later), `XcodeProjectReader` (`device-ios`),
  `SecretProvider` (`secrets`) and `ProjectRepository` (`persistence`: where each project was last opened, most recent
  first).

### Inspection

`ProjectInspector::inspect` tells the kind from the files, then asks `XcodeProjectReader` about a native iOS app:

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
  Run action. Each is an `AppTarget`; `crampet init` writes one (D49) and `BuildStrategy` builds it. The same scheme
  building the same app from two containers (two workspaces holding one project) is one target.
- Asking about the schemes has a time limit, 10 minutes by default (`TIMEOUT`): each scheme costs an `xcodebuild`
  call, and the first may resolve Swift packages.
- Errors from the reader (no Xcode: `TOOLCHAIN_MISSING`; a project `xcodebuild` can't load: `PROCESS_FAILED`) are
  thrown; an unsupported kind is not.

### `crampet.yaml`

Crampet reads it strictly, like flow files (D17, through the shared `YAML` module,
[ADR-0013](adr/0013-shared-yaml-module.md)): unknown keys, unknown keywords and values of the wrong kind are
`CONFIG_INVALID` errors with the file, line and column (``crampet.yaml:9:1: Unknown key `timeout` in the config``).
It writes it canonically: fixed key order, defaults left out (as D22 for flows), comments not kept (O4).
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
  ios: { model: iPhone 17, os: "27" }   # os optional: any (D66); a run creates a missing simulator
                                  # services: { off: [siri] } or { fast: true, keep: [push] }: D84, default all on
environments:                     # names for `--env`; each lists the names its flows read (D35, D40)
  staging:                        # values: env vars, then the gitignored .crampet/env/staging.env
    vars: [TEST_USER_EMAIL]       # ${vars.…}: env var NAME or NAME=… in the file
    secrets: [TEST_USER_PASSWORD] # ${secrets.…}: env var SECRET_NAME or SECRET_NAME=… in the file
defaults:
  timeoutMs: 10000                # a step's wait when it has no timeoutMs (D14)
  verificationRuns: 3             # clean runs that make a flow golden or verify a heal
  retries: 0                      # times a run runs a failed flow again (D85); `run --retries` wins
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
dangerousLabels: []               # agents ask before tapping these; whole label, any case or accents (06-agents §2)
```

- `agent` names the coding agent (`claude` until Codex, #198); `model` names that agent's models, so the app clears it
  when a role's agent changes. The app's Agents screen writes this section, rewriting the file in canonical form (O4).
- A budget may set only some limits; the others keep the role's defaults. Only the operator and the healer have
  budgets: the other roles are single calls, and a `budget` on them is an error.
- Without `os`, a run boots the model's simulator already booted before one on a newer OS; only creating one, when the
  model has none, takes the newest installed runtime.
- Values that must match the app (interruption titles and buttons, dangerous labels) are written double-quoted.
- A device locale or OS version that isn't one is `CONFIG_INVALID` without a line: `Device` checks it when Engine maps
  the section, since `Projects` doesn't know `Device`'s types.

## Flows

The flow's types (`Flow`, `Step`, `Step.Action`, `ElementSelector` and its grades, `Template`, `FlowPatch`) are
specified in [04-flow-format](04-flow-format.md). They are decoded strictly from the flow file and have no `Serialize`:
the canonical writer writes them. The context also owns the YAML codec, the canonical writer, the Maestro exporter
(planned), `FlowLibrary` (a project's flows, checked as a set: unique ids, every `runFlow` resolves; D32),
`FlowSummary` (a flow's header without its steps) and the `FlowRepository` port, implemented by `FlowFiles` in
`persistence`. See [04 The project's flows](04-flow-format.md#the-projects-flows).

## Device (platform-neutral)

`crates/device`. The platform adapter normalises its driver's raw tree into `ElementNode`s (`elements/`), the same on
every platform; a `Snapshot` is one generation of that tree plus the system's surfaces (alerts, permission prompts,
the keyboard), and a ref is valid only for its generation. Rules the types don't show:

- `nativeType` is opaque to the domain: it is only echoed into an `ElementQuery`, so the driver re-finds the exact type
  (D2). A role is never sent back.
- `label` is the accessible name and `text` what static text shows, on every platform (D64).
- Whether an element is hittable is the driver's call at action time, not a snapshot trait; a switch's on/off is its
  `value`.
- A snapshot carries no screenshot: `DeviceSession::screenshot` takes one apart.
- An `ElementFingerprint`, captured at action time, is what synthesis picks selectors from (D33): equal fingerprints are
  the same element on an unchanged screen ([05 §1.2](device-layer/interfaces.md#12-element-fingerprints)).
- What a platform can't do throws `UNSUPPORTED` (the back button on iOS). A capability set (hardware back,
  clearing state in place, biometrics, push) arrives with Android (D19).

`ElementQuery`, the `DeviceLifecycle` / `UiDriver` ports and `DeviceSession` are in
[05-device-layer §1](device-layer/interfaces.md#1-interfaces).

**`InteractionTrace`** (`crates/device/src/trace.rs`) is the record of what an agent did on the device, in order.
`agent-tools` records it, redacted through the session's secret scope (boundary 7), and `engine` keeps it in the session's
folder; Authoring synthesises from it and Healing reads it as evidence. Its entries are the device actions (the
tool, the element as the screen showed it before the action, and whether the screen changed, the wait timed out or
the tool refused), the agent's step boundaries (`mark_step`), `finish` with its proposed assertions, the agent's notes
and the human's replies.
- An element is its `ElementFingerprint` together with the redacted snapshot it was picked from (D69), so the trace
  reads on its own and synthesis can check a selector against the screen it was written for.
- A proposed assertion is structured (D68): an intent in words, a check (visible, or text equals) and an element of
  the screen it was made on: the final one for `finish`, the step's own for `mark_step`.

An `ArtifactRef` (a file in a session's artifacts directory: a screenshot, a video) and `Cost` (USD, tokens, turns,
wall-clock) join Primitives with the first context that needs them.

## Execution

`crates/execution`. A `Run` is one execution of a flow selection against one build, in a session whose folder holds
its events and evidence. Its `Setup` pins it (D37): platform, device, OS, locale, build fingerprint, revision, trigger,
environment and heal mode. The device name is the simulator's own, so on one a run created it reads
"Crampet iPhone 17 (iOS 27.0)", not the model (owner's choice, #199).

- **Results.** A `RunResult` is one flow's run: `passed`; `failed` (the app isn't as a step expects); `error` (the run
  couldn't go on); `flaky` (passed on a retry, after failing, D85). Its steps include nested `runFlow` steps by `StepPath` (`s1/s3`); a step is `skipped` when it was
  optional and its element didn't show. Every step keeps its snapshot, secrets redacted, and a screenshot with
  `evidence: { screenshots: every-step }` (D26). A `Divergence` is where a run stopped, for triage and healing.
- **History.** `RecordedResult` is a result as history keeps it: no evidence (that's in the D30 files), plus the
  canonical text of the flow that ran and of every flow it called (D23, D37). `RunRepository` is the port, over
  `crampet.sqlite`, a rebuildable index (D37); only Engine writes.
- **Matching.** `SelectorMatcher` is `ElementSelector` × `Snapshot` → `ElementNode` (boundary 9). A miss or an
  ambiguity is a result, not an error: the runner polls (D14). A step matched through a fallback is drift, reported as
  a warning.
- **Runner.** Deterministic, no LLM (boundary 4). Engine builds its `DeviceSession`; healing reuses it.

## Authoring

`crates/authoring`. The `Plan` is what the Planner proposes and the human edits and approves; `plan.rs` holds its
invariants, and approval waits until every open question is answered (D52). `AuthoringSession` is a value type Engine
holds, with pure transitions (D50, below). It keeps the project's flows at the start, which are what a plan may reuse,
and doesn't hold the trace, which is in the session folder.

The agent ports, implemented by `agents`: `Planner`, `Explorer` (one agent conversation per session, resumed turn by
turn; a turn ends with `finish` or `ask_user`) and `SynthesisReviewer`, which returns a `ReviewPatch`: a `FlowPatch` on the draft that `review_patch.rs` checks only prunes or polishes actions and never drops or loosens an assertion ([06-agents §1](06-agents.md#the-synthesiser-pass)).

**The `Synthesizer`** turns the trace and the plan into a flow draft with no model (boundary 4); the Synthesiser pass
(#30) only refines it, as a patch ([06-agents §1](06-agents.md#1-roles)). Engine gives it the flow's id, name and
intent, how it launched the app (the draft's `preconditions.launchApp`) and the values of the plan's variables.
- **Steps.** The plan's reused flows come first, as `runFlow`. Each traced action is a step; a refused one, a `wait_for`
  that timed out, and a `scroll` or `hide_keyboard` that changed nothing leave none. `relaunch` is `launchApp` with
  the launch's arguments, and `clearState` if the tool cleared the app's data; `back` taps the back button it recorded. `long_press` and `swipe` are
  `UNSUPPORTED` until flows can say them.
- **Intents.** The actions before a step boundary take its intent: one action as it is, several as
  `<intent>: <what it does>`. Actions after the last boundary say what they do (`Tap “Continue”`).
- **Checks where they happened (D68).** A boundary's assertions are written after that plan step's actions and
  before the next step's, through the rules below; `finish`'s follow the last step. The same check on the same element
  repeated by `finish` with no action in between is written once. A plan step the draft says nothing about is reported
  to the person at review, by name (a `warning` log, so also in the event log): one the Operator marked that left no
  step and no check (a scroll counts once the next element's step writes it), or, when it marked fewer steps than the
  plan has, one no boundary names (trimmed, case-insensitively; the last step counts as covered by `finish`'s checks or
  by actions after the last boundary). It can miss a skipped step when the Operator marks as many steps as the plan
  has, in other words. A step that finds the app already in that state legitimately leaves nothing, so the report
  says what the recording left and asks the person to check, never calls it an error, and saving isn't blocked. The
  recording card at review lists the steps' checks with the final ones.
- **Text.** `fill_secret` types `${secrets.NAME}`. Typed text, a label or text in a selector, or an asserted text that
  is exactly a plan variable's value is that `${vars.NAME}`, so the flow doesn't mix the variable with its recorded
  value; identifiers stay literal. A selector never uses a string that redaction marked, which the run can't match; an
  asserted text holding one becomes `assertVisible` with a `note`.
- **Selectors.** The best that finds the element alone on its screen, checked with `SelectorMatcher` as a run would,
  the match having the recorded fingerprint (D33): its identifier, then role and label (or text), each alone and then
  inside one of its ancestors, nearest first (`childOf`, which keeps the grade); then by position (`role` alone, then an
  `index`); a `point` last, only for `tapOn`, the one step that can run it (an element that needs one anywhere else, or
  after a scroll, is refused). An identifier gets the best role-and-label selector as its
  fallback; a grade D or F selector gets a `note` saying so. An element on a system surface is refused: flows answer
  those with `handleAlert`.
- **Waiting (D14).** Steps wait implicitly, and no step sleeps. A `wait_for` an action on the same element follows
  within the same plan step is dropped; otherwise it's a `waitFor` (`gone` is `state: absent`). `gone` by text with no
  element is a `waitFor` on that `text`. A wait no step can say (on a system surface, or `visible` by text with no
  element) leaves none. A wait that took more than half the project's default timeout gives its step, the action that
  replaced it, or the next step if it left none, a `timeoutMs` of twice what it took, in whole seconds.
- **Scrolling.** Scrolls that changed the screen become a `scrollUntilVisible` for the next element a step finds, in
  the last direction, with `maxScrolls` at least twice their count. If a plan step ended first, that step keeps its
  intent; a `relaunch` drops them, and so does the end of the trace.
- **Assertions.** The last `finish`'s proposed assertions end the flow as `assertVisible` or `assertText`, without
  fallbacks. A `visible` check on a list or scroll view asserts something inside it instead, with a `note`: SwiftUI
  doesn't always report a container's identifier. That is an element shown whole and found alone on the screen
  (grade A or B): one a step acted on, else one with an identifier, else a control whose label isn't its shown text
  and has no digit; nearest the middle first. With none, the container itself. The selector is scoped by `childOf`
  the container's role, not its identifier. So it guarantees the element is in *a* list or scroll view, not in that
  one: another screen's list holding the same element passes too. And a label that is data without a digit is only
  caught by the human reviewing the draft.
- **A rejected recording** isn't in the trace: the Engine relaunches the app where the reused flows leave it and
  starts the trace over, so the draft is the walk the human approved (the log keeps the rejected one's entries).
- Not done yet: loosening a selector to `contains`/`matches` when the trace saw an element's text change. Dead-end
  branches stay in the draft; the Synthesiser pass prunes them.

## Healing

**Being built (M11).** The design is [07-healing](07-healing.md) and [ADR-0021](adr/0021-heal-sessions.md). A failure
is classed as `drift`, `regression`, `flaky`, `environment` or `unknown`, by plain rules or by the Triager. A
`HealProposal` (the aggregate) carries its run and flow, the least sure triage behind its repairs, the repairs, the
number of verification runs and its cost; its evidence is in its session's folder. A repair is a `HealPatch` of one
flow file, which holds the flow it was made from. A proposal is `pending`, `accepted`, `rejected`, `superseded` or
`autoApplied`. The heal policy is 07's. Ports: `Triager` and `Healer` (`agents`), `HealRepository` (`persistence`).

`HealRepository` keeps two files in the session's folder and a row in the index's `heals` table
([02 §5.1](02-architecture.md#51-the-index-crampetsqlite)). `proposal.json` is the proposal, written once when the
session ends, with the secrets already redacted; `decision.json` is the decision, and there is one at most. The row
holds what a list shows and can be rebuilt from the folder (D37). `superseded` is in neither: it's worked out on
each read from the checkout's flow files (D23).

## Sessions (application layer)

A session is an `engine` concept: a long-running, event-logged use case with an id, a state machine and a cost. Each
kind wraps its context's model: `AuthoringSession` (Authoring), `Run` (Execution), `HealSession` (Healing), and
code repair (phase 2). A run session's states are `SessionState` (`crates/engine/src/session_event/`); an authoring
session's are `AuthoringState`, logged as `authoringStateChanged`, and a heal session's are `HealSession`'s `State`.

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
  AwaitingReview --> Exploring: rejectRecording(feedback) (relaunched, trace restarted, claude --resume)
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
questions and answers can't be empty.

Engine runs it (#34, [08 §3](08-interfaces.md#3-engine-public-api)): `AuthoringPipeline` acts in each state and feeds
the result in, and `reply` feeds the human's. `preparing` is a run's build and device, then the app's clean launch and
the plan's reused flows with `Runner`; a reused flow that fails fails the session. A `CONFIRMATION_REQUIRED` refusal
makes the Operator ask, and an answer that confirms allows each refused label once. `verifying` runs the draft
`defaults.verificationRuns` times in a row (3 by default), each from its clean launch, and stops at the first run that
fails: that run's error, prefixed `Run k of N failed:`, is the `verificationFailed` input, and each run that ran is a
`draftVerified` in the log. Synthesis can't change between attempts without a new trace, so a
failed verification retries only the deterministic draft, when the Synthesiser pass had changed it, and otherwise
fails.

### Run session (Engine, over Execution's `Run`)
```mermaid
stateDiagram-v2
  [*] --> Queued
  Queued --> Building
  Building --> PreparingDevice: built (incremental: quick when up to date)
  Building --> Error: build failed
  PreparingDevice --> Executing: simulator booted, app installed, driver healthy (the driver may be up already, started while the app built)
  PreparingDevice --> Error: device/driver unavailable
  Executing --> Executing: next flow
  Executing --> Completed: all flows done
  Executing --> Error: the driver stopped too often, or didn't start again (D86)
  Queued --> Cancelled: cancel
  Building --> Cancelled: cancel
  PreparingDevice --> Cancelled: cancel
  Executing --> Cancelled: cancel
  Completed --> [*]
  Error --> [*]
  Cancelled --> [*]
```
Each state is a `SessionState`, logged as a `stateChanged` event ([08 §3](08-interfaces.md#3-engine-public-api));
a terminal one ends the run, with the `Run.Status` of the same name. The run itself starts (`runStarted`, its row in
the index) between `PreparingDevice` and `Executing`, once its setup is known (D51): a session that ends in `Error`
before that has no run.
Unless the run's heal mode is `off`, its failures are healed after it has ended, in heal sessions of their own
([ADR-0021](adr/0021-heal-sessions.md)).

`Abandoned` isn't a transition of the machine: it is what a reader reports for a session in any non-terminal state whose
process died (killed, crashed), so its log never got a terminal event. The writer holds `session.lock` while it can
write; a free lock and a log without a terminal entry mean the writer is gone ([ADR-0016](adr/0016-session-lock-for-orphaned-sessions.md)).
It is derived on every read and never logged, so the log and the index stay as the dead process left them.

### Heal session (Healing · `HealSession`)
The session decides and Engine acts, as with authoring. The steps are [07-healing](07-healing.md).
```mermaid
stateDiagram-v2
  [*] --> SuspectedRegression: rules, the app crashed
  [*] --> EnvironmentIssue: rules, the device or driver failed
  [*] --> Reproducing: rules can't tell
  [*] --> Proposed: a fallback to promote (no device, no agent)
  Reproducing --> Flaky: passes, same build
  Reproducing --> Resolved: passes, another build
  Reproducing --> EnvironmentIssue
  Reproducing --> SuspectedRegression: the app crashed
  Reproducing --> Triaging: fails
  Triaging --> EnvironmentIssue
  Triaging --> SuspectedRegression
  Triaging --> Healing: drift
  Triaging --> NeedsHuman: unknown, flaky, low confidence or no answer
  Healing --> Verifying: a patch that passes the invariants
  Healing --> SuspectedRegression: intent unreachable
  Healing --> NeedsHuman: no allowed patch, or budget spent
  Verifying --> Healing: fails at the same step, once
  Verifying --> Triaging: fails at another step, 3 repairs at most
  Verifying --> NeedsHuman: tries or repairs used up
  Verifying --> SuspectedRegression: the app crashed
  Verifying --> EnvironmentIssue
  Verifying --> Proposed: N/N passed
  Proposed --> [*]
  Flaky --> [*]
  Resolved --> [*]
  EnvironmentIssue --> [*]
  SuspectedRegression --> [*]
  NeedsHuman --> [*]
```
A repair's own step is the one it repairs and any it inserts: failing there drops the repair, and failing anywhere
else keeps it. From every state but the terminal ones, a failing build, device or driver goes to `environmentIssue`,
another error to `failed` and a cancel to `cancelled`; a Triager or Healer that gives no answer, a spent budget
included, goes to `needsHuman`. A proposal's own status
(`accepted`, …) isn't a session state: a person decides after the session has ended.
