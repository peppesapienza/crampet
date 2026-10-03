# Spike S4 — Claude Code integration

Date: 2026-10-03 · Claude Code 2.1.288 · macOS 27.
Reproduce with `spikes/04-claude-code/run.sh` (every scenario; `ANTHROPIC_API_KEY` needed for all but `connect`).
Output: `.build/spike-04/report.md`, one `<scenario>.events.txt` per scenario, and the transcripts under
`.build/spike-04/claude-config/`.

**Status: partly done.** Everything that doesn't call the model is verified. The scenarios that do
(operator turn, structured output, resume, SIGINT, `--max-turns`, `--max-budget-usd`, system prompt replace vs
append) are written but haven't run yet. They run with `ANTHROPIC_API_KEY` (`--bare`) or with the Claude login of
Crampet's config directory ([ADR-0012](../adr/0012-claude-login-in-crampets-config-dir.md), without `--bare`); without
either, `run.sh` prints the one-time `claude auth login` command. Fill in the Results table from `report.md` when they have.

## What was built
Real code, following [ADR-0011](../adr/0011-shared-processes-and-http-modules.md):
- **`Processes`** (`CrampetProcesses`): `ProcessRunner` moved out of `DeviceIOS`, plus `startStreaming` (stdout as lines
  split on LF only, stderr to a file) and `ProcessCommand.inheritsEnvironment`.
- **`HTTP`** (`CrampetHTTP`): a loopback HTTP/1.1 server on SwiftNIO. The driver now serves through it; the
  `NWListener` server is gone.
- **`AgentTools`**: `AgentToolServer` hosts one MCP server per tool session at `/mcp/<id>` with its own bearer token, on
  the SDK's `StatelessHTTPServerTransport`. `AgentTool` pairs a JSON Schema with typed Swift code.
- **`Agents`**: `ClaudeCodeBackend` runs one `claude --bare -p` per turn and decodes stream-json into
  `ClaudeCodeEvent`s. It also covers `ClaudeCodeTurn` (arguments) and `ClaudeCodeConfiguration` (executable,
  `CLAUDE_CONFIG_DIR`, credentials, environment allow-list).
- **Harness** `spikes/04-claude-code`: placeholder `observe`/`tap`/`finish` tools and nine scenarios.

## Results

| Question | Answer | How we know |
|---|---|---|
| Can the MCP Swift SDK serve HTTP in-process? | **Yes.** `StatelessHTTPServerTransport` (0.12.1) on `CrampetHTTP`; no stdio shim needed (O2) | SDK client tests in `AgentToolServerTests`; `claude` below |
| Does `--mcp-config` (HTTP + bearer header) connect under `--bare`? | **Yes**: `system/init` → `mcp_servers: [{name: crampet, status: connected}]`, tools `mcp__crampet__{finish,observe,tap}` | `connect` scenario ✅ |
| Are built-in tools off? | **Yes** with `--tools ""`: `system/init.tools` lists only the MCP tools | `connect` ✅; `builtins-denied` pending |
| Driver on NIO | E2E suite + S1 pass: 0 wrong-target taps, tap median 470 ms, cold start 10.7 s; clean driver build 26 s → 49 s | `CRAMPET_E2E=1 swift test`, `spikes/01-driver/run.sh` |
| `--json-schema` with stream-json | pending (`structured`) | |
| `--resume` | pending (`resume`) | |
| SIGINT ends the turn cleanly and still reports cost | pending (`interrupt`) | |
| `--max-turns`, `--max-budget-usd` | flags accepted (`--max-turns` isn't in `--help`); behaviour pending | |
| `--system-prompt` vs `--append-system-prompt` | pending (`operator` vs `append-system-prompt`: turns, tokens, $) | |

## Findings
1. **`--bare` doesn't isolate us from the user's setup.** In 2.1.288 it skips hooks (from settings and plugins), LSP,
   CLAUDE.md discovery, auto-memory and keychain reads. It still loads the user's **plugins, skills and agents** (we saw
   a marketplace hooks plugin listed in `system/init`). With `--tools ""` the model can't invoke them, but they shape
   the context. **Decision (owner, 2026-10-03):** `ClaudeCodeBackend` sets `CLAUDE_CONFIG_DIR` to a Crampet-owned
   directory (`~/Library/Application Support/Crampet/claude`; CI: a workspace directory). With it, only Claude
   Code's built-in plugins, skills and agents remain, and transcripts land at
   `<config>/projects/<cwd-slug>/<session-id>.jsonl`.
2. **The environment must not be inherited.** A `claude` started from a process that itself runs under Claude Code
   inherits `ANTHROPIC_BASE_URL` (the host's API proxy), messaging socket/token, account and session ids, `CLAUDECODE`.
   `ClaudeCodeBackend` passes only an allow-list (`PATH`, `HOME`, `TMPDIR`, user, shell, locale, proxy and CA
   variables) plus the credentials and `CLAUDE_CONFIG_DIR` (`ProcessCommand.inheritsEnvironment = false`).
3. **Without closed stdin, `claude -p` waits 3 s and prints a warning on stdout**, inside the JSON stream.
   `startStreaming` gives the child no stdin; the decoder also tolerates non-JSON lines (`.other`).
4. **Options that take several values swallow a trailing prompt** (`--tools`, `--allowedTools`, `--mcp-config` are
   variadic). The prompt goes right after `-p`, and prompts starting with `-` are rejected.
5. **The bearer token stays off the command line**: the MCP config is written to a 0600 file in the session's working
   directory and passed by path.
6. **Auth failures are results, not crashes**: no key gives a normal `result` with `is_error: true`,
   `terminal_reason: api_error` and text "Not logged in · Please run /login", exit status 0. `ClaudeCodeBackend`
   returns it, and callers check `isError`.
7. **stream-json split on LF only.** JSON allows unescaped U+2028/U+2029 in strings, and swift-subprocess's default
   `.lineBreaks` splits on them, so `startStreaming` splits on `\n`.
8. **A Claude login is per config directory.** `claude auth status` with Crampet's `CLAUDE_CONFIG_DIR` says
   `loggedIn: false` even when `~/.claude` is logged in through claude.ai: the Keychain entry is keyed to the directory.
   The user signs in once with that directory (`ClaudeCodeConfiguration.loginCommand`). `--bare` never reads OAuth, so
   those turns run without it, and `system/init` still lists only Claude Code's built-in plugins
   ([ADR-0012](../adr/0012-claude-login-in-crampets-config-dir.md)).
9. `system/init` also reports `capabilities` (e.g. `interrupt_receipt_v1`, `msg_lifecycle_v1`), `claude_code_version`
   and `apiKeySource`, which is enough for O3's feature detection and a `doctor` check.

## Still to do in S4
- Run the model scenarios with a key (cheap: Haiku by default, `--model` to compare) and fill in the table.
- Pick `--system-prompt` vs `--append-system-prompt` from those numbers, and record it in 06-agents.
- Then go/no-go on ADR-0007 together with S5.
