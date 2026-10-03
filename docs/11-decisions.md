# 11 — Owner decisions & open questions

Decisions the owner made. Don't reopen them without asking. Structural ones are also captured in ADRs.

## Decided (2026-09-26)

| # | Question | Decision | Consequences | ADR |
|---|---|---|---|---|
| D0 | Implementation language | **All Swift.** No Node, no TS sidecar | One SwiftPM package linked by app + CLI; own device driver; LLM via Claude Code CLI | [0001](adr/0001-all-swift-core.md) |
| Q1 | Audience | **Open source, with a possible commercial side later** (open-core) | Public-quality docs, contributor setup, attribution for anything borrowed; commercial features plug in behind protocols | [0009](adr/0009-mit-open-core.md) |
| Q1b | Licence | **MIT** | Permissive; compatible with reading or borrowing MIT code (agent-device, AXe) with attribution | [0009](adr/0009-mit-open-core.md) |
| Q2 | First iOS UI backend | **Own XCUITest runner (CrampetDriver)** | Public APIs, real devices possible later, significant edge-case work (see 05) | [0002](adr/0002-own-xcuitest-driver.md) |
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
| D7 | Agent auth for local development | **A developer may use their own Claude subscription** (`claude setup-token` → `CLAUDE_CODE_OAUTH_TOKEN`, `Authentication.developerSubscription`), opt-in, for spikes and local runs (2026-10-03). The product still requires an API key or Bedrock/Vertex | Those turns run without `--bare` (it never reads OAuth); isolation comes from Crampet's `CLAUDE_CONFIG_DIR`, `--strict-mcp-config`, `--tools ""`. Never offered to Crampet's users, never in CI defaults | [0007](adr/0007-claude-code-agent-backend.md) |
| D6 | Role vocabulary | **A native type gets its own `Role` only when it behaves differently** (`menuButton`, `disclosure`, `radio`, `checkbox`); position comes from the tree (a toolbar button is a `button` in a `toolbar`) (2026-10-03) | One platform-neutral language for the agent view, flow selectors and the app; the exact type stays in `nativeType` | [05 §4](05-device-layer.md#4-snapshot-normalisation--elementnode) |
| — | Future Android | **Design seams now, build in M7** | Platform-neutral `DevicePort`, `ElementNode`, driver HTTP API, selector overrides; Linux-buildable core | [0008](adr/0008-platform-neutral-device-layer.md) |

## Still open (working assumption in bold; confirm when reached)

| # | Question | Working assumption | Needed by |
|---|---|---|---|
| O1 | Driver distribution: build on first use vs ship prebuilt `.xctestrun` products | **Build on first use**, cached per Xcode build | M1 |
| O2 | MCP transport: in-process streamable HTTP vs stdio shim over a Unix socket | **In-process HTTP**: the SDK's `StatelessHTTPServerTransport` on `CrampetHTTP` (SwiftNIO), [ADR-0011](adr/0011-shared-processes-and-http-modules.md); confirm with `claude --bare` in S4 | M0/S4 |
| O3 | Minimum Claude Code version and feature detection strategy | **Pin a minimum in `doctor`**; feature-detect via `system/init.capabilities` | M2 |
| O4 | YAML comments in flows are not preserved on rewrite; notes go in `note:` | **Accept** (canonical writer) | M1 |
| O5 | Name/convention of the test-bypass launch argument | **`-crampetTestMode`**, documented for app teams | M2 |
| O6 | Should `crampet mcp` (standalone device tools for any agent) ship in v1? | **Yes, if cheap after M2**; it's good for adoption | M5 |
| O7 | Where the commercial boundary sits (hosted runners, shared history, team review) | **Undecided**; keep protocols clean | post-v1 |
| O8 | Telemetry for OSS builds | **None by default**; opt-in only if ever added | M5 |
