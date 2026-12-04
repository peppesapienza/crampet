# 0011 — Shared `Processes` and `HTTP` modules; SwiftNIO for HTTP
Status: Accepted · Date: 2026-10-03 · Amended by [ADR-0018](0018-rust-rebuild-with-gpui.md) (2026-12-05): Rust libraries

## Context
S4 (Claude Code integration) needs two things that only one module had so far:
- **Starting child processes.** `Agents` has to start `claude`, read its stream-json output line by line, and
  send SIGINT to cancel a turn. `ProcessRunner` (swift-subprocess, with timeouts and signals) lives in `DeviceIOS`,
  and adapters don't import each other.
- **A loopback HTTP server.** `AgentTools` has to host the MCP endpoint. The MCP Swift SDK (0.12.1) ships
  `StatelessHTTPServerTransport`, which is framework-agnostic: it turns an `HTTPRequest` into an `HTTPResponse`
  (one JSON body, no SSE) but doesn't open a socket. The only server we have is the driver's hand-written
  `NWListener` server in `Driver/Server` (178 lines, one request per connection, no response headers, fixed port).

swift-nio is already resolved in `Package.resolved` (2.103.0) because the MCP SDK declares it, and the SDK's
conformance server (`MCPConformance/Server/HTTPApp.swift`) hosts these transports on NIO.

## Decision
Add two **infrastructure modules**, a new kind next to `Primitives` in the [ADR-0010](0010-ddd-bounded-contexts.md)
table. They hold generic technical plumbing, so they're named after the technology. This is a deliberate exception
to "name the domain concept":

| Kind | Folder → module | Owns | Dependencies |
|---|---|---|---|
| Infrastructure | `Processes` → `CrampetProcesses` | `ProcessCommand`, `ProcessOutput`, `ProcessRunning`, `ProcessRunner`, `RunningProcess`; line-streamed stdout for long-running children | Primitives, swift-subprocess |
| Infrastructure | `HTTP` → `CrampetHTTP` | `HTTPServer` (loopback only, OS-assigned port allowed, bound port readable), `HTTPRequest`, `HTTPResponse` with headers | NIOCore, NIOPosix, NIOHTTP1 |

- **One HTTP stack.** `Driver/Server` and `AgentTools` both serve through `CrampetHTTP`. The `NWListener` server and
  its hand-written HTTP parsing are deleted, so `Driver` no longer needs the `#if canImport(Network)` guard and
  becomes fully Linux-buildable.
- **swift-subprocess is used only by `Processes`.** `DeviceIOS` keeps the Xcode-specific helpers (`.xcrun`,
  `Xcode`) as extensions over `ProcessCommand`.
- **Who may import them:** adapters (`DeviceIOS`, `Agents`, `AgentTools`, …) and `Driver/Server`. Domain contexts and
  `Primitives` never do.
- **`Driver` stays one module.** ADR-0010 said to revisit the `API/` + `Server/` split "if the server grows a heavy
  dependency". `Server/` now pulls in NIO, but the host already links NIO through `AgentTools`, so splitting would
  save the host nothing.
- **MCP transport (closes O2, pending S4 validation):** in-process, `StatelessHTTPServerTransport` on
  `CrampetHTTP`. Each agent session gets its own MCP `Server` + transport, routed by path (`/mcp/<session>`) and
  guarded by a per-session bearer token. The stdio shim (`crampet mcp-bridge`) is dropped from the plan.

## Alternatives considered
- **Keep the `NWListener` server and extend it for MCP** (headers, port 0): smallest change, no NIO in the driver. The owner
  preferred a battle-tested, Apple-maintained HTTP implementation over growing hand-written parsing.
- **NIO only in `AgentTools`, driver unchanged:** keeps NIO out of the driver's first-use build (O1), but two HTTP
  servers drift apart.
- **Hummingbird / Vapor on top of NIO:** routing and middleware we don't need for two loopback endpoints; more
  dependencies.
- **swift-subprocess directly in `Agents`**, or **Foundation `Process`:** duplicates the signal and timeout logic, or
  is inconsistent with `DeviceIOS` and awkward under Swift 6 strict concurrency.

## Consequences
+ One HTTP/1.1 implementation (keep-alive, chunked bodies, proper parsing) for the driver and the MCP endpoint.
+ `Driver` drops its only platform guard; the boundary-10 exception in AGENTS.md goes away.
+ Process handling (timeouts, SIGINT/SIGTERM/SIGKILL, log capture) is written once.
− NIO compiles into the driver's UI-test bundle, so the first driver build (O1: built on first use, then cached)
  gets slower. Measure it in S4.
− Two technology-named modules, an exception to the ADR-0010 naming rule.
− The driver server is rewritten, so the S1 wrong-target and E2E driver tests must be rerun on the simulator.
− NIO becomes a direct dependency (ADR-0001's list gains it; swift-subprocess moves from "device adapters" to
  `Processes`).

## Validation
- S4: `claude --bare -p` with `--mcp-config` (HTTP) connects to the `CrampetHTTP` + `StatelessHTTPServerTransport`
  endpoint: `system/init` reports `crampet` as connected and tool calls round-trip.
- The CrampetDriver E2E suite (`CRAMPET_E2E=1`) passes unchanged on the NIO server.
- Record the clean `build-for-testing` time of the driver before and after in `docs/spikes/04-claude-code.md`.
