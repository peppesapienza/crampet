# 0010 — DDD bounded contexts; prefixed modules, unprefixed folders
Status: Accepted · Date: 2026-09-27 · Amended by [ADR-0018](0018-rust-rebuild-with-gpui.md) (2026-12-05): the modules become crates

## Context
The bootstrap package had a grab-bag `CrampetModel` module that every other module depended on, plus
technology-named modules (`CrampetRunner`, `CrampetStore`, `CrampetMCP`). The owner prefers DDD: every type belongs
to a context you can name, and the folder structure should read as the domain (`Flows/`, `Device/`), not as a
repeated product prefix.

## Decision
**Bounded contexts, one module each.** Folder = context name; module = `Crampet` + folder, set with `path:`.

| Kind | Folder → module | Owns |
|---|---|---|
| Primitives | `Primitives` → `CrampetPrimitives` | typed IDs, `CrampetError`, `Platform`, `ArtifactRef`, `Cost` |
| Core domain | `Flows` → `CrampetFlows` | `Flow` aggregate, steps, selectors + grades, `FlowPatch`, YAML codec, Maestro export, `FlowRepository` port |
| Core domain | `Execution` → `CrampetExecution` | `Run` aggregate, results, `Divergence`, `Runner`, `SelectorMatcher` |
| Core domain | `Authoring` → `CrampetAuthoring` | `AuthoringSession`, `Plan`, `Synthesizer`; ports `Planner`, `Explorer`, `SynthesisReviewer` |
| Core domain | `Healing` → `CrampetHealing` | `HealProposal` aggregate, triage, `HealPolicy`, patch invariants; ports `Triager`, `Healer`, `ProposalRepository` |
| Supporting | `Projects` → `CrampetProjects` | `Project` aggregate, config, targets, environments, builds, inspector; ports `BuildStrategy`, `SecretProvider` |
| Supporting | `Device` → `CrampetDevice` | `ElementNode`, `Snapshot`, `ElementQuery`, `InteractionTrace`, capabilities; ports `DeviceLifecycle`, `UIDriver`; `DeviceSession` |
| Published language | `Driver` → `CrampetDriver` | `API/`: driver HTTP API types; `Server/`: driver-side HTTP server + router |
| Adapter | `DeviceIOS` → `CrampetDeviceIOS` | simctl lifecycle, driver client, driver build/launch |
| Adapter | `Agents` → `CrampetAgents` | Claude Code backend, prompts, implementations of the Authoring and Healing agent ports |
| Adapter | `AgentTools` → `CrampetAgentTools` | MCP device-tool server, guards, trace recording |
| Adapter | `Persistence` → `CrampetPersistence` | GRDB repositories, artifact store, event logs |
| Adapter | `Secrets` → `CrampetSecrets` | Environment-variable and per-environment dotenv file providers for secrets and variables (the Keychain was deferred, D39, D40) |
| Application | `Engine` → `CrampetEngine` | use cases, sessions, orchestration; `Engine` façade actor |

[ADR-0011](0011-shared-processes-and-http-modules.md) later added two infrastructure modules, `Processes` and `HTTP`;
[ADR-0013](0013-shared-yaml-module.md) moved the Yams exception below from `Flows` to a shared `YAML` module.

**Dependency rule:** `Primitives` ← domain contexts ← adapters ← `Engine` ← app & CLI.
- Domain contexts never import adapters or third-party SDKs, except Yams in `Flows` (the flow file format is that
  context's published language).
- Ports are owned by the context that needs them; adapters implement them; `Engine` wires them.
  `Agents` implements the Authoring and Healing ports, so those contexts don't depend on `Agents`.
  `Engine` passes the `AgentTools` endpoint to `Agents`.

**Placement decisions that follow:**
- `SelectorMatcher` moves from Device to Execution. `Selector` is a Flows concept; Device knows only elements
  and exact-match `ElementQuery`s, so Device doesn't depend on Flows.
- The trace is `Device.InteractionTrace`, produced by both Authoring and Healing.

**Naming rules:**
- Module = `Crampet` + folder, always.
- Contexts use plural or activity names; types use domain nouns.
- Never name a type the same as its module; hence the façade actor is `Engine` in `CrampetEngine`.
- The shared module is `Primitives`, not "SharedKernel" (owner preference, 2026-09-28): value types only
  (IDs, errors, small value objects), no behaviour. The name itself discourages it becoming a grab-bag.
- Name the domain concept, not the technology (`AgentTools`, not `MCP`).
- Prefer subfolders inside a module to extra modules when the parts change together (owner preference,
  2026-09-29). `Driver` is one module with `API/` (the contract) and `Server/` (driver side); the host-side client
  stays in `DeviceIOS`. A split into `DriverAPI` + `DriverServer` was considered and rejected: the host would
  avoid linking a few hundred lines of unused server code, at the cost of one more module to follow. Revisit only
  if the server grows a heavy dependency. Don't name anything `DriverKit` (an Apple framework).

## Alternatives considered
- **Fully unprefixed module names** (`import Flows`): shortest imports, but module names are global across the
  dependency graph (`MCP` collides with the MCP SDK; `Kernel` with an Apple framework), and a context module
  can't safely contain a same-named type.
- **Prefixed folders too** (previous layout): no benefit beyond folder = module; noisy tree.
- **Layer-grouped modules** (`Domain`, `Adapters`, `Engine`): fewer modules and faster builds, but no compile-time
  boundaries between contexts.
- **Shared `Model` module**: rejected. An anaemic grab-bag that couples every context to every type.

## Consequences
+ Context boundaries are enforced by the compiler; domain modules are pure and Linux-buildable by construction.
+ Folder names read as the domain; module names can't collide with SDK or Apple modules.
− About 14 modules plus the CLI: more `Package.swift` entries, and imports differ from folder names by the prefix.
− Some types need a deliberate home (e.g. `InteractionTrace`, `SelectorMatcher`); record new placements here or in 03-domain-model.

## Validation
- `swift build` succeeds with this graph (done 2026-09-27).
- M1 code review: no adapter or SDK imports in domain modules. A lint script can enforce this later.
