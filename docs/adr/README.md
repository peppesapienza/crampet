# Architecture Decision Records

One file per decision: `NNNN-kebab-title.md`. Never rewrite an accepted ADR's decision. Supersede it with a new
one and set the old one's status to `Superseded by NNNN`.

| ADR | Title | Status |
|---|---|---|
| [0001](0001-all-swift-core.md) | All-Swift core linked in-process by app and CLI | Superseded by 0018 |
| [0002](0002-own-xcuitest-driver.md) | Own XCUITest driver (CrampetDriver) + simctl behind `DevicePort` | Accepted |
| [0003](0003-own-flow-ir-maestro-export.md) | Own Flow IR; Maestro export-only | Accepted |
| [0004](0004-interpreter-runner.md) | Crampet interprets flows itself; host matches, driver acts by identity | Proposed |
| [0005](0005-healing-produces-proposals.md) | Healing produces verified proposals, never silent rewrites | Accepted |
| [0006](0006-no-app-sandbox.md) | Ship the Mac app without App Sandbox | Accepted |
| [0007](0007-claude-code-agent-backend.md) | Agents run on Claude Code headless (API key) with Crampet MCP tools | Accepted; auth amended by 0012 |
| [0008](0008-platform-neutral-device-layer.md) | Platform-neutral device layer for future Android | Accepted |
| [0009](0009-mit-open-core.md) | MIT licence, open-core model | Accepted |
| [0010](0010-ddd-bounded-contexts.md) | DDD bounded contexts; prefixed modules, unprefixed folders | Accepted; amended by 0018: the modules are crates |
| [0011](0011-shared-processes-and-http-modules.md) | Shared `Processes` and `HTTP` modules; SwiftNIO for HTTP | Accepted; amended by 0018: Rust libraries |
| [0012](0012-claude-login-in-crampets-config-dir.md) | Agents may use the user's own Claude login, made in Crampet's config directory | Accepted; config directory amended by 0017 |
| [0013](0013-shared-yaml-module.md) | A shared `YAML` module for Crampet's YAML files | Accepted; amended by 0018: the YAML library |
| [0014](0014-macos-ui-package.md) | A local package for the Mac app's UI | Superseded by 0018 |
| [0015](0015-packages-and-apps-layout.md) | Packages and apps: the repo's layout | Superseded by 0018 |
| [0016](0016-session-lock-for-orphaned-sessions.md) | A lock the session's writer holds tells an orphaned session from a live one | Accepted |
| [0017](0017-own-claude-login-by-default.md) | Agents use the user's own Claude Code login by default, and their own variables | Accepted |
| [0018](0018-rust-rebuild-with-gpui.md) | Rebuild Crampet in Rust for macOS, Linux and Windows, with a GPUI app | Accepted; libraries Proposed until R0 |
| [0019](0019-keep-the-driver-between-runs.md) | Keep the driver running between runs, inside the process that started it | Accepted |
| [0020](0020-a-background-service-for-the-driver.md) | A background service that keeps the driver between `crampet` commands | Accepted |
| [0021](0021-heal-sessions.md) | A heal is its own session, after the run | Accepted |

"Accepted" = owner decision (see [../11-decisions.md](../11-decisions.md)). M0 spikes may still surface technical
facts that require a superseding ADR. "Proposed" = technical default awaiting M0/M1 validation.

## Template

```markdown
# NNNN — Title
Status: Proposed | Accepted | Superseded by NNNN
Date: YYYY-MM-DD

## Context
## Decision
## Alternatives considered
## Consequences
## Validation (how/when we'll know it was right)
```
