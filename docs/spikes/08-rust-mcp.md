# Spike R2 — rmcp's streamable HTTP server with `claude -p` (#271)

Date: 2026-12-05 · Rust 1.100.1 · rmcp 3.12.1 · axum 0.8.9 · Claude Code 2.1.337 · macOS 27 (arm64); the server
alone was also run on Linux (`rust:1.100`), and Windows was compiled only.
Code: [`spikes/rust/mcp/`](../../spikes/rust/mcp) (its own Cargo workspace). Reproduce with
`cargo run -- target/spike-mcp` there. That runs HTTP checks, then one `claude -p` with a wrong token (stopped at
its `init` event, before any model call) and one with the right token (a single tool call on `haiku`). Captured
JSON-RPC: [`spikes/rust/mcp/captures/`](../../spikes/rust/mcp/captures).

**Outcome: done on macOS with the user's own Claude login; Linux and Windows and the API-key path (`--bare`) are open.**
- A real `claude -p`, started with `ClaudeCodeCLI.Turn`'s flags, connects to the rmcp server, sees
  `mcp__crampet__observe` and `mcp__crampet__tap`, and calls `tap {"ref":"e3"}`. The result comes back to the model
  (`"Tapped e3. Screen: Home"`). It took 2 turns, cost $0.0012 and ran in 8.3 s.
- A missing or wrong token gets 401, and `claude` then reports the server as `"failed"` in its `init` event.
  `OperatorAgent` already checks this (`isConnected`).
- Shutdown: cancelling the server's `CancellationToken` makes `axum::serve` return in 0–2 ms, and new connections are
  refused.
- **The protocol changes, but nothing the agent sees does.** Claude Code 2.1.337 first sends `server/discover` at
  MCP `2026-07-28`, the stateless, session-less version. rmcp 3.12 supports it. The Swift SDK (0.12.1) rejects it, and
  `claude` falls back to `initialize` at `2025-11-25`. Tool names, descriptions, schemas and the tool result the model
  sees are identical in both runs.

## What was built
`src/main.rs` mirrors `AgentToolServer` and `ClaudeCodeCLI`:
- **Server:** `StreamableHttpService` with `NeverSessionManager`, `legacy_session_mode(false)`,
  `json_response(true)` and no SSE keep-alive. Like Swift's `StatelessHTTPServerTransport`, that gives one JSON
  response per POST, no `Mcp-Session-Id`, and 405 on GET. It's mounted at `/mcp/<session-id>` on `127.0.0.1:0`, behind
  an axum middleware that answers 404 for any other path and 401 unless `Authorization: Bearer <token>` matches
  (compared in constant time). The token is 32 random bytes in hex, as in `String.randomToken()`.
- **Tools:** two dummy tools, `observe` (no arguments) and `tap` (the `refSchema` shape, `additionalProperties: false`).
  An unknown tool or bad arguments returns an error *result*, not a protocol error, as `AgentTool` does.
- **`--mcp-config`:** the same JSON as `ClaudeCodeCLI.Turn.mcpConfig()`
  (`{"mcpServers":{"crampet":{"headers":{"Authorization":"Bearer …"},"type":"http","url":…}}}`), written with mode
  0600.
- **`claude`:** `-p <prompt> --output-format stream-json --verbose --permission-mode dontAsk --tools ""
  --strict-mcp-config --mcp-config <file> --allowedTools mcp__crampet__*`, plus `--model haiku --max-turns 3`. The
  environment is cleared down to `Configuration.inheritedVariables`, with no `CLAUDE_CONFIG_DIR`, so the default
  `~/.claude` login is used (ADR-0017).
- **Comparison:** `--upstream <file>` keeps the same paths and token checks but forwards each request to Swift's real
  `AgentToolServer`. That server was hosted, with the same two tools, by a temporary Swift test that wasn't
  committed. The same `claude` invocation was recorded against each server.

## The two exchanges (captured)

| Step | rmcp 3.12.1 | Swift `AgentToolServer` (MCP Swift SDK 0.12.1) |
|---|---|---|
| 1 | `server/discover` (`2026-07-28`) → 200, `supportedVersions` up to `2026-07-28`, `capabilities: {tools: {}}`, server info in `_meta` | `server/discover` → **400** `-32600 Unsupported protocol version: 2026-07-28` |
| 2 | — | `initialize` (`2025-11-25`) → 200, `capabilities: {tools: {listChanged: false}}` |
| 3 | — | `notifications/initialized` → 202 |
| 4 | — | `GET` (SSE stream) → 405 |
| 5 | `tools/list` → 200, plus `resultType: "complete"`, `cacheScope: "private"`, `ttlMs: 0` | `tools/list` → 200 |
| 6 | `tools/call tap` → 200, `content` plus `isError: false`, `resultType: "complete"` | `tools/call tap` → 200, `content` only |

`claude` sends `Mcp-Method`, `Mcp-Name` and `Mcp-Protocol-Version` headers and a `_meta` block on every request
(`clientInfo`, `clientCapabilities`, `claudecode/toolUseId`), and it advertises the `tasks` extension. rmcp answered
none of these with anything the model sees.

**Differences that would change what agents see: none found.** The tool list (names, descriptions, input schemas
byte for byte) and the `tool_result` content are the same in both stream-json logs. Differences on the wire only:
1. `isError: false` on a successful result; Swift leaves it out (`isError ? true : nil`). Both mean "not an error"
   to the client.
2. Extra 2026-07-28 fields (`resultType`, `cacheScope`, `ttlMs`). rmcp strips them for clients that negotiate an
   older version.
3. `capabilities.tools` is `{}` rather than `{listChanged: false}`. The meaning is the same.
4. Three requests per turn instead of six, and no `initialize`. `AgentToolServer`'s workaround of a fresh server for
   a second `initialize` (resumed Operator turns) has nothing to do on the new protocol. On older protocols, rmcp's
   stateless mode serves each `initialize` independently, so the workaround isn't needed there either. As in Swift,
   the session's state has to live in the tools, not in the handler, because the service factory runs per request.

Reading the stream-json is unchanged, with one addition: the `init` event's `mcp_servers` entries now carry
`"source": "dynamic"`, which `ClaudeCodeEvent`'s decoder ignores.

## Open items
- **Linux:** the server runs and passes the HTTP checks (401, 401, 404, 405, 200, clean shutdown) in `rust:1.100`.
  `claude -p` against it wasn't run there, because the container has neither Claude Code nor a login.
- **Windows:** the spike compiles (`cargo clippy --target x86_64-pc-windows-msvc -D warnings`) but has never run.
  Still to check there: `claude` reaching `127.0.0.1`, and the `--mcp-config` file's permissions (0600 has no Windows
  equivalent; the file needs an ACL or a per-user directory).
- **API key (`--bare`):** not run, because no `ANTHROPIC_API_KEY` was set. The server side is the same; the run
  only checks that `--bare` still reads `--mcp-config`.
- **Several sessions on one listener:** the spike serves one. The crate needs a path-parameter route that looks the
  session up and calls its own `StreamableHttpService` (`tower::ServiceExt::oneshot`), plus `closeSession` → 404.
- **rmcp moves fast** (3.x, with protocol `2026-07-28` and SEP-numbered fields). Pin the minor version and bump on
  purpose, as for GPUI.

## Recommendation for `crampet-agent-tools`
- Use rmcp's `StreamableHttpService` in stateless JSON mode (`NeverSessionManager`, `legacy_session_mode(false)`,
  `json_response(true)`) behind our own axum middleware for the bearer token and the per-session paths. rmcp's own
  `auth` feature is an OAuth client and doesn't fit. Keep rmcp's default `allowed_hosts` (loopback only), which guards
  against DNS rebinding.
- Implement `ServerHandler::list_tools`/`call_tool` by hand over `AgentTool` (JSON Schema text → `Tool::new`).
  Don't use rmcp's `#[tool]` macros: the schemas are hand-written and must stay byte for byte (§2 of 13).
- Return `CallToolResult::success`/`error` and accept the `isError: false` difference, or set `is_error = None` on
  success for a byte-identical result. That's cosmetic; decide it when porting `AgentToolServerTests`.
- **Crates (ADR-0018):** `rmcp` 3.12 (`server`, `transport-streamable-http-server`), `axum` 0.8, and `tokio-util` 0.7,
  which rmcp's server config takes a `CancellationToken` from. The spike used `rand` 0.10 for the token; rmcp already
  depends on it.
