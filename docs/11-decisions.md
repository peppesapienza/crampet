# 11 — Owner decisions & open questions

Decisions the owner made. Don't reopen them without asking. Structural ones are also captured in ADRs.

## Decided (2026-09-26)

| # | Question | Decision | Consequences | ADR |
|---|---|---|---|---|
| D0 | Implementation language | **All Swift.** No Node, no TS sidecar | One SwiftPM package linked by app + CLI; own device driver; LLM via Claude Code CLI | [0001](adr/0001-all-swift-core.md) |
| Q1 | Audience | **Open source, with a possible commercial side later** (open-core) | Public-quality docs, contributor setup, attribution for anything borrowed; commercial features plug in behind protocols | [0009](adr/0009-mit-open-core.md) |
| Q1b | Licence | **MIT** | Permissive; compatible with reading or borrowing MIT code (agent-device, AXe) with attribution | [0009](adr/0009-mit-open-core.md) |
| Q2 | First iOS UI backend | **Own XCUITest runner (CrampetDriver)** | Public APIs, real devices possible later, significant edge-case work (see 05). Confirmed after S1/S5: go (2026-10-05) | [0002](adr/0002-own-xcuitest-driver.md) |
| Q3 | LLM access | **Claude Code CLI (`claude --bare -p`) + API key**, behind `AgentBackend` | Device tools via Crampet's MCP endpoint; subscription login not used; phase-2 code agent comes almost free | [0007](adr/0007-claude-code-agent-backend.md) |
| Q4 | Maestro compatibility | **Export-only** | Own Flow IR is canonical; strict, lossy-documented exporter; no import | [0003](adr/0003-own-flow-ir-maestro-export.md) |
| Q5 | CI heal mode default | **`propose`** | CI fails on the original failure; proposals are artifacts; `auto` is opt-in | [0005](adr/0005-healing-produces-proposals.md) |
| Q6 | Test data | **Shared test users + HTTP hooks** | `.crampet/hooks/*.yaml`; single device in v1 avoids collisions | — |
| Q7 | OTP / 2FA | **In-app test bypass (`-crampetTestMode`) + `ask_user` fallback** | Golden flows can't depend on human input; phase 2 can propose the bypass | — |
| Q8 | Run history | **Local only in v1**, behind the repository ports (`RunRepository`, `ProposalRepository`) implemented by `Persistence` | Shared store is a commercial candidate | — |
| Q9 | Flow files | **`.crampet/flows/**/*.flow.yaml`** | | — |
| Q10 | Budgets | **Moderate**: authoring 80 turns / $5 / 20 min; heal 40 turns / $2 / 10 min | Defaults in `crampet.yaml`, overridable | — |
| Q11 | Min macOS | **macOS 27** | No availability checks for current SwiftUI APIs | — |
| D1 | Module structure | **DDD bounded contexts**: `Primitives`, `Flows`, `Execution`, `Authoring`, `Healing`, `Projects`, `Device` + adapters + `Engine`. **Folders unprefixed, modules prefixed** (`Sources/Flows` → `CrampetFlows`). Shared module named `Primitives`. Colocate with subfolders rather than adding modules (`Driver/{API,Server}`) | Dependency rule enforced by the module graph; `SelectorMatcher` lives in Execution | [0010](adr/0010-ddd-bounded-contexts.md) |
| D2 | Element identity across the device layer | **`ElementNode` keeps an opaque `nativeType`** next to `role`; the Device `ElementQuery` echoes `nativeType`, never `role` (2026-09-30) | `Role` is for matching only; the driver always gets the exact raw type back; domain code never inspects `nativeType` | [0008](adr/0008-platform-neutral-device-layer.md) |
| D3 | `CrampetError` shape | **`{ code, message, hint? }`, no `underlying`** (2026-09-30) | Stays `Sendable` + `Codable`; adapters fold the cause into `message`/`hint` | — |
| D4 | Faster input | **No private XCTest API** (e.g. `XCSynthesizedEventRecord`); speed comes from an app-side `-crampetDisableAnimations` launch argument (2026-10-02) | Public XCTest only: ~330 ms per tap floor with animations off; nothing to break on Xcode updates | [0002](adr/0002-own-xcuitest-driver.md) |
| D5 | Where the agent view lives | **`Snapshot.agentView()` in `Device`** (2026-10-02) | The `observe` tool (AgentTools) and the triage/heal prompts (Agents, which can't import AgentTools) render the same tree | [05 §4](05-device-layer.md#4-snapshot-normalisation--elementnode) |
| D7 | Claude auth without an API key | **The user's own Claude login, made in Crampet's `CLAUDE_CONFIG_DIR` with `claude auth login`** (Anthropic's flow; Crampet never sees the token), for users as well as developers (2026-10-03). An API key wins when configured; CI uses API keys. Not `claude setup-token`, not the user's `~/.claude` | Turns run without `--bare`; isolation from Crampet's config dir, `--strict-mcp-config`, `--tools ""` | [0012](adr/0012-claude-login-in-crampets-config-dir.md) |
| D8 | Default model | **Sonnet for every role** (2026-10-04; `claude-sonnet-5-5` in S5, named by alias since D12). Opus isn't used by default; Haiku only once evals show no loss | S5: 5/5 in 10 turns for ~$0.026 and ~24 s vs Haiku's ~$0.038 and ~30 s (Sonnet's input was almost all cache reads) | [06 §4](06-agents.md#4-models--budgets), [S5](spikes/05-agent-loop.md) |
| D9 | What action tools return | **The settled screen** (2026-10-03): `tap`/`fill`/`hide_keyboard` wait until the screen changed and two snapshots agree (or ~3 s) and return "changed"/"nothing visible changed" with the new agent view | No `observe` after every action, about half the turns; the effect check of 05 §1.1 step 5 is part of every action | [06 §2](06-agents.md#2-device-tools-served-by-agenttools) |
| D10 | Ref stability | **Refs belong to the session** (2026-10-04): an element keeps its ref while its identity is unique without an index and it's within 24 pt of where it was; anything else gets a new, never reused number | Batched actions on untouched elements work (S5: stale-ref errors 3/6 → 0/10); a stale ref is still refused, so a batched tap can't land on another screen's element | [05 §1](05-device-layer.md#1-interfaces) |
| D11 | Overlapping device calls | **Queue, first come first served** (2026-10-04): `DeviceSession` runs `observe`/`tap`/`fill`/`hideKeyboard` one at a time; a cancelled waiting call leaves the queue without running | Concurrent MCP clients and a UI preview can't interleave snapshots or refs; a queued action resolves its ref against the screen at its turn | [05 §1](05-device-layer.md#1-interfaces) |
| D12 | How a role names its model | **A Claude Code alias (`sonnet`), never a hard-coded id** (2026-10-05). Claude Code resolves it to the latest model of the family; the resolved id from `system/init` goes into the session's event log. `crampet.yaml` (`agents.<role>.model`) or `--model` can pin a full id | New models need no Crampet release; agent behaviour can change with a Claude Code update, so evals rerun on a new model and recordings name the model that made them | [06 §4](06-agents.md#4-models--budgets) |
| D6 | Role vocabulary | **A native type gets its own `Role` only when it behaves differently** (`menuButton`, `disclosure`, `radio`, `checkbox`); position comes from the tree (a toolbar button is a `button` in a `toolbar`) (2026-10-03) | One platform-neutral language for the agent view, flow selectors and the app; the exact type stays in `nativeType` | [05 §4](05-device-layer.md#4-snapshot-normalisation--elementnode) |
| — | Future Android | **Design seams now, build in M7** | Platform-neutral `DevicePort`, `ElementNode`, driver HTTP API, selector overrides; Linux-buildable core | [0008](adr/0008-platform-neutral-device-layer.md) |

## Still open (working assumption in bold; confirm when reached)

| # | Question | Working assumption | Needed by |
|---|---|---|---|
| O1 | Driver distribution: build on first use vs ship prebuilt `.xctestrun` products | **Build on first use**, cached per Xcode build | M1 |
| O2 | MCP transport: in-process streamable HTTP vs stdio shim over a Unix socket | **Closed (S4, 2026-10-03): in-process HTTP**, the SDK's `StatelessHTTPServerTransport` on `CrampetHTTP` (SwiftNIO); `claude` connects ([ADR-0011](adr/0011-shared-processes-and-http-modules.md)) | M0/S4 |
| O3 | Minimum Claude Code version and feature detection strategy | **Pin a minimum in `doctor`**; feature-detect via `system/init.capabilities` | M2 |
| O4 | YAML comments in flows are not preserved on rewrite; notes go in `note:` | **Accept** (canonical writer) | M1 |
| O5 | Name/convention of the test-bypass launch argument | **`-crampetTestMode`**, documented for app teams | M2 |
| O6 | Should `crampet mcp` (standalone device tools for any agent) ship in v1? | **Yes, if cheap after M2**; it's good for adoption | M5 |
| O7 | Where the commercial boundary sits (hosted runners, shared history, team review) | **Undecided**; keep protocols clean | post-v1 |
| O8 | Telemetry for OSS builds | **None by default**; opt-in only if ever added | M5 |
