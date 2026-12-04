# 12 — References, prior art & verified facts

Facts below were gathered from official docs and repos on **2026-09-26**. Unless marked "verified locally" they
still need confirming in M0; update this file with what was actually observed.

## Claude Code headless (our agent runtime)
Docs: https://code.claude.com/docs/en/headless · CLI reference: https://code.claude.com/docs/en/cli-reference
- The docs recommend running `claude -p` as a subprocess to drive the agent loop from languages without an Agent SDK.
- `--bare` (observed in 2.1.288, S4): skips hooks (from settings and plugins), LSP, plugin sync, auto memory, keychain
  reads and CLAUDE.md discovery, and **never reads OAuth/subscription credentials**. It uses `ANTHROPIC_API_KEY` (or
  `apiKeyHelper` via `--settings`) or Bedrock/Vertex/Foundry creds. It **still loads the user's plugins, skills and
  agents**; an own `CLAUDE_CONFIG_DIR` removes them.
- `--tools ""` disables every built-in tool; `--strict-mcp-config` ignores MCP servers other than `--mcp-config`'s.
  `--max-turns` is accepted but not listed in `--help`; `--max-budget-usd` and `--session-id <uuid>` are.
- `--tools`, `--allowedTools` and `--mcp-config` are variadic: put the prompt right after `-p`.
- Without closed stdin, `-p` waits 3 s and prints a warning on stdout.
- Output: `--output-format text|json|stream-json`. `stream-json` needs `--verbose`; add `--include-partial-messages` for token deltas.
  The final `result` carries result, `session_id`, usage and `total_cost_usd`. `system/init` lists `mcp_servers`
  (with status), `mcp_server_errors` and `capabilities`. `system/api_retry` events report retries.
- Structured output: `--output-format json --json-schema '<schema>'` → `structured_output`.
- Tools/permissions: `--allowedTools`, `--disallowedTools`, `--permission-mode dontAsk|acceptEdits|auto`, and
  `--permission-prompts none` (v2.1.259+). MCP via `--mcp-config <file-or-json>`. System prompt via `--system-prompt`,
  `--append-system-prompt[-file]`.
- Conversations: `--resume <session_id>`, `--continue`.
- Signals: SIGINT ends the turn cleanly; SIGTERM exits with 143 and leaves the turn unfinished.
- **Policy** ([legal and compliance](https://code.claude.com/docs/en/legal-and-compliance), read 2026-10-03): third
  parties may not offer Claude.ai login in their own apps, route requests through Free/Pro/Max credentials for their
  users, or collect/store/intermediate Claude.ai credentials or tokens; it doesn't prevent an end user signing in to the
  unmodified Claude Code binary with their own subscription. Hence [ADR-0012](adr/0012-claude-login-in-crampets-config-dir.md). A `CLAUDE_CONFIG_DIR` gets its own Keychain login entry; `--bare` reads only API keys / `apiKeyHelper`.
- T3 Code (https://github.com/pingdotgg/t3code) drives installed agent CLIs on the user's own logins (`claude auth login`). Branding: don't present Crampet as
  "Claude Code"; "Powered by Claude" is allowed.
- Default model for all roles: Sonnet (D8, from S5), passed as the alias `sonnet` (D12). `claude --help` (2.1.289):
  `--model` takes "an alias for the latest model" or a full name; `system/init`'s `model` is the resolved id
  (`sonnet` → `claude-sonnet-5-5`, `haiku` → `claude-haiku-4-5-20251001`, `opus` → `claude-opus-5-5`; checked
  2026-10-05 with `--bare` and no key, so no request was billed).
- MCP tool calls from one assistant message run sequentially in Claude Code unless a tool is marked
  `readOnlyHint: true` (community-reported, https://claudeissues.com/issue/14353; S5 agrees). Codex CLI runs them in
  parallel with `supports_parallel_tool_calls` or `readOnlyHint`. Hence `DeviceSession`'s FIFO queue (D11).
- `claude auth status` only reads the stored login: it said `loggedIn: true` for logins whose refresh then failed
  ("OAuth session expired and could not be refreshed", S5). Check a login with a real request.

## iOS automation prior art (read for ideas; we build our own driver)
- **agent-device** (Callstack, MIT): https://github.com/callstackincubator/agent-device
  - Its iOS runner, `apple/runner`, is a Swift/ObjC XCUITest bundle (~120 files) serving HTTP via `Network.framework`.
    It includes handling for text-entry readiness, system modals, snapshot fallbacks, tap-point policy and a command
    journal for idempotent retries. This is the best reference for CrampetDriver's edge cases (verified by reading the repo tree).
  - It retired automatic self-healing (`replay -u` is now a no-op) over wrong-target risk, which informs ADR-0005.
  - Its `.ad` replay scripts, Maestro export and `REPLAY_DIVERGENCE` reports (step + screen + ranked suggestions) are useful design references.
- **AXe** (MIT, Swift CLI): https://github.com/cameroncooke/AXe. Simulator-only automation via idb frameworks (HID input +
  accessibility). Alternative backend we chose not to start with.
- **idb** (Meta, MIT): https://github.com/facebook/idb. `idb_companion` (native, gRPC); active.
- **WebDriverAgent** (Appium): https://github.com/appium/WebDriverAgent. ObjC XCUITest HTTP server (WebDriver protocol).
- **xcuitest-agentic**: https://github.com/autom8ion/xcuitest-agentic. Deterministic XCUITest core with a Claude Code layer
  for planning and healing; similar philosophy (no LLM at test time).

## Android (future)
- Appium UiAutomator2 server (Apache-2.0): https://github.com/appium/appium-uiautomator2-server
- Compose: `Modifier.testTag` + `semantics { testTagsAsResourceId = true }` exposes tags as `resource-id` to UiAutomator.
- Plain `adb shell input text` can't inject non-ASCII text (agent-device documents this and ships a test IME).

## Maestro
- CLI (Apache-2.0): https://github.com/mobile-dev-inc/maestro · Docs: https://docs.maestro.dev
- YAML flows: an `appId` header, `---`, then commands. Crampet borrows command naming and exports to it; no runtime dependency.

## Swift ecosystem
- MCP Swift SDK: https://github.com/modelcontextprotocol/swift-sdk (0.12.x ships `StatelessHTTPServerTransport` / `StatefulHTTPServerTransport`: framework-agnostic, no socket; we host them on SwiftNIO)
- Yams (YAML), GRDB (SQLite), swift-argument-parser.
- SwiftNIO: https://github.com/apple/swift-nio (`NIOCore`, `NIOPosix`, `NIOHTTP1`; only in the `HTTP` module)
- swift-subprocess 1.x: https://github.com/swiftlang/swift-subprocess (process spawning, only in the `Processes` module; no escaping `Execution` handle in 1.0)

## Rust ecosystem (the rebuild, ADR-0018; gathered 2026-12-05, unverified until M4)
- GPUI: https://gpui.rs, Zed's GPU-accelerated UI framework. It's being split out of the Zed monorepo into its own
  repository. The last official crates.io release (0.2.x) lagged the repo for about a year, and forks fill the gap
  (`gpui-ce`, Longbridge's `gpui-kit`/`gpui-base`). M4 picks the source and pins it (R-O3).
- gpui-component (Longbridge): https://github.com/longbridge/gpui-component, a component library on GPUI with
  inputs, lists and tables. A candidate for the hard widgets (R-O4).
- rmcp, the official Rust MCP SDK: https://github.com/modelcontextprotocol/rust-sdk (3.x on docs.rs). Its streamable
  HTTP server (`transport-streamable-http-server`, `StreamableHttpService`) is a tower service, so it mounts on axum.
- `serde_yaml` is unmaintained (archived 2024), so the YAML candidates are `saphyr` and `serde-saphyr` (M4).
- tokio, hyper/axum, reqwest, rusqlite, clap, serde: the usual crates; versions are pinned in the workspace.
