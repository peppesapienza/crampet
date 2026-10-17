# Decisions: Product and stack

Part of [11 — Owner decisions](../11-decisions.md). Don't reopen these without asking.

| # | Question | Decision | Consequences | ADR |
|---|---|---|---|---|
| D0 | Implementation language | **All Swift.** No Node, no TS sidecar | One SwiftPM package linked by app + CLI; own device driver; LLM via Claude Code CLI | [0001](../adr/0001-all-swift-core.md) |
| Q1 | Audience | **Open source, with a possible commercial side later** (open-core) | Public-quality docs, contributor setup, attribution for anything borrowed; commercial features plug in behind protocols | [0009](../adr/0009-mit-open-core.md) |
| Q1b | Licence | **MIT** | Permissive; compatible with reading or borrowing MIT code (agent-device, AXe) with attribution | [0009](../adr/0009-mit-open-core.md) |
| Q2 | First iOS UI backend | **Own XCUITest runner (CrampetDriver)** | Public APIs, real devices possible later, significant edge-case work (see 05). Confirmed after S1/S5: go (2026-10-05) | [0002](../adr/0002-own-xcuitest-driver.md) |
| Q11 | Min macOS | **macOS 27** | No availability checks for current SwiftUI APIs | — |
| D1 | Module structure | **DDD bounded contexts**: `Primitives`, `Flows`, `Execution`, `Authoring`, `Healing`, `Projects`, `Device` + adapters + `Engine`. **Folders unprefixed, modules prefixed** (`Sources/Flows` → `CrampetFlows`). Shared module named `Primitives`. Colocate with subfolders rather than adding modules (`Driver/{API,Server}`) | Dependency rule enforced by the module graph; `SelectorMatcher` lives in Execution | [0010](../adr/0010-ddd-bounded-contexts.md) |
| D3 | `CrampetError` shape | **`{ code, message, hint? }`, no `underlying`** (2026-09-30) | Stays `Sendable` + `Codable`; adapters fold the cause into `message`/`hint` | — |
| D20 | Simulator for E2E tests | **`CRAMPET_E2E_DEVICE_ID` (a UDID) in every E2E suite**, default an "iPhone 17" (2026-10-05) | Parallel runs (worktrees, agents) each pass their own simulator; one simulator runs one XCUITest session at a time | AGENTS.md |
| — | Future Android | **Design seams now, build in M7** | Platform-neutral `DevicePort`, `ElementNode`, driver HTTP API, selector overrides; Linux-buildable core | [0008](../adr/0008-platform-neutral-device-layer.md) |
