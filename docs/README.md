# Crampet docs

Start with [../AGENTS.md](../AGENTS.md) for the summary, boundaries and conventions.

1. [Vision](01-vision.md): problem, goals, non-goals, glossary
2. [Architecture](02-architecture.md): modules, boundaries, pipelines, persistence, cross-cutting concerns
3. [Domain model](03-domain-model.md): entities and state machines
4. [Flow format](04-flow-format.md): the Crampet Flow IR spec (draft v0)
5. [Device layer](05-device-layer.md) (index; parts in `device-layer/`): DevicePort, CrampetDriver (XCUITest), simctl, Android plan
6. [Agents](06-agents.md): roles, MCP tools, Claude Code backend, budgets, evals
7. [Healing](07-healing.md): triage, heal pipeline, invariants, policy
8. [Interfaces](08-interfaces.md): driver HTTP API, MCP surface, Engine API, CLI
9. [App](09-macos-app.md): app structure, screens, distribution
10. [Roadmap](10-roadmap.md): milestones and exit criteria (tasks: [project board](https://github.com/users/peppesapienza/projects/3))
11. [Decisions](11-decisions.md) (index; groups in `decisions/`): owner decisions + remaining open questions
12. [References](12-references.md): Claude Code, prior art, Android, Maestro facts
13. [Rust rebuild](13-rust-rebuild.md): the crate map, the GPUI app, and how the port from Swift was checked (ADR-0018)
- [Benchmarks](benchmarks/README.md): Crampet against Maestro and agent-device, and how to rerun them
- [ADRs](adr/README.md)
- Spike findings (M0 and later, archive, not maintained): [S1 driver](spikes/01-driver.md), [S2 simctl](spikes/02-simctl.md), [S3 agent view](spikes/03-agent-view.md), [S4 Claude Code](spikes/04-claude-code.md), [S5 agent loop](spikes/05-agent-loop.md), [S6 frame stream](spikes/06-frame-stream.md)
