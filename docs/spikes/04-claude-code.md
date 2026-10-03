# Spike S4 — Claude Code integration

Date: 2026-10-03 · Claude Code 2.1.288 · macOS 27 · Xcode 27.0.
Reproduce with `spikes/04-claude-code/run.sh [--model M] [scenario …]`. Output: `.build/spike-04/report.md` and one
`<scenario>.events.txt` per scenario; transcripts land in Crampet's config directory
(`~/Library/Application Support/Crampet/claude/projects/`).
Credentials: `ANTHROPIC_API_KEY` (runs with `--bare`), or else the Claude login of Crampet's config directory
([ADR-0012](../adr/0012-claude-login-in-crampets-config-dir.md)). Without either, `run.sh` runs only `connect` and
prints the one-time sign-in command.

**Outcome.** The integration works. `claude` connects to Crampet's in-process MCP endpoint with no built-in tools,
isolated from the user's own setup, with an API key or the user's own Claude login. That settles O2, ADR-0011 and
ADR-0012. **Still open:** the scenarios that call the model haven't produced numbers yet. In the last run
(2026-10-03 17:23) Crampet's config directory wasn't signed in, so only `connect` ran. They decide `--system-prompt`
vs `--append-system-prompt` and confirm `--json-schema`, `--resume`, SIGINT and the budget flags (see the end of this
document).

## What was built
Real code, not throwaway:
- **`Processes`** (`CrampetProcesses`, [ADR-0011](../adr/0011-shared-processes-and-http-modules.md)): `ProcessRunner`
  moved out of `DeviceIOS`, plus `startStreaming` (stdout as lines split on LF only, stderr to a file) and
  `ProcessCommand.inheritsEnvironment`.
- **`HTTP`** (`CrampetHTTP`, ADR-0011): a loopback HTTP/1.1 server on SwiftNIO. The driver serves through it; the
  `NWListener` server is gone.
- **`AgentTools`**: `AgentToolServer` hosts one MCP server per tool session at `/mcp/<id>` with its own bearer token,
  on the SDK's `StatelessHTTPServerTransport`. `AgentTool` pairs a JSON Schema with typed Swift code; thrown errors
  become error results the agent sees.
- **`Agents`**:
  - `ClaudeCodeBackend` runs one `claude -p` per turn and decodes stream-json into `ClaudeCodeEvent`s. Cancelling the
    task sends SIGINT, keeps the final result, and sends SIGTERM after a grace period.
  - `ClaudeCodeTurn` builds the arguments.
  - `ClaudeCodeConfiguration` holds the executable, Crampet's `CLAUDE_CONFIG_DIR`, the authentication (`.api` or
    `.claudeLogin`) and the environment allow-list.
  - `ClaudeCodeBackend.login()` reads `claude auth status`.
- **Harness** `spikes/04-claude-code`: placeholder `observe`/`tap`/`finish` tools and nine scenarios: `connect`,
  `operator`, `append-system-prompt`, `builtins-denied`, `structured`, `resume`, `interrupt`, `max-turns`,
  `max-budget`.
- Tests: `ProcessesTests` (17), `HTTPTests` (5), `AgentToolsTests` (4), `AgentsTests` (19, against a fake `claude` that
  replays stream-json), on top of the existing suites. The DeviceIOS E2E suite and spike S1 pass on the NIO driver.

## Results

| Question | Answer | Evidence |
|---|---|---|
| Can the MCP Swift SDK serve HTTP in-process? | **Yes.** `StatelessHTTPServerTransport` (0.12.1) on `CrampetHTTP`. The stdio shim isn't needed (O2 closed) | `AgentToolServerTests` with the SDK's client; `connect` |
| Does `--mcp-config` (HTTP + bearer header) connect? | **Yes**, with and without `--bare`: `mcp_servers: [{name: crampet, status: connected}]`, tools `mcp__crampet__{finish,observe,tap}` | `connect` ✅ (API-key mode and login mode) |
| Are built-in tools off? | **Yes**, with `--tools ""`: `system/init.tools` lists only the MCP tools | `connect` ✅; `builtins-denied` not run yet |
| Is the user's setup kept out? | **Yes**, with Crampet's `CLAUDE_CONFIG_DIR` and an allow-listed environment: `system/init` lists only Claude Code's built-in plugins (`cc-plugin-agents-md`, `-telemetry`, `-plugin-authoring`), also without `--bare` | `connect` ✅; findings 1–2 |
| Auth without an API key? | **Yes**: the user's own Claude login, made once in Crampet's config directory ([ADR-0012](../adr/0012-claude-login-in-crampets-config-dir.md)) | `claude auth status` per directory; finding 8 |
| Driver on NIO | E2E suite and S1 pass: 0 wrong-target taps, tap median 470 ms (S1: 468), cold start 10.7 s (S1: 12.2). A clean driver build goes from 26 s to 49 s | `CRAMPET_E2E=1 swift test`, `spikes/01-driver/run.sh` |
| `--json-schema` with stream-json | **not measured yet** (`structured`) | |
| `--resume` with our `--session-id` | **not measured yet** (`resume`) | |
| SIGINT: clean stop, cost still reported | **not measured yet** (`interrupt`); the backend's handling is unit-tested against a fake | `ClaudeCodeBackendTests` |
| `--max-turns`, `--max-budget-usd` | Both flags accepted (`--max-turns` isn't in `--help`); behaviour **not measured yet** | |
| `--system-prompt` vs `--append-system-prompt` | **not measured yet** (`operator` vs `append-system-prompt`: turns, tokens, $) | |

## Findings
1. **`--bare` doesn't keep the user's setup out.** In 2.1.288 it skips hooks (from settings and plugins), LSP,
   CLAUDE.md discovery, auto-memory and keychain reads. It still loads the user's plugins, skills and agents: a
   marketplace hooks plugin showed up in `system/init`. **Decision:** `ClaudeCodeBackend` always sets `CLAUDE_CONFIG_DIR`
   to a Crampet-owned directory (`~/Library/Application Support/Crampet/claude`; in CI, a workspace directory). With it
   only Claude Code's built-ins remain, and transcripts land at `<config>/projects/<cwd-slug>/<session-id>.jsonl`.
2. **The environment must not be inherited.** A `claude` started by a process that itself runs under Claude Code
   inherits its `ANTHROPIC_BASE_URL` (the host's API proxy), messaging socket and token, account and session ids, and
   `CLAUDECODE`. `ClaudeCodeBackend` passes only an allow-list (`PATH`, `HOME`, `TMPDIR`, user, shell, locale, proxy
   and CA variables) plus the credentials and `CLAUDE_CONFIG_DIR`.
3. **Without closed stdin, `claude -p` waits 3 s and prints a warning on stdout**, inside the JSON stream.
   `startStreaming` gives the child no stdin, and the decoder tolerates non-JSON lines (`.other`).
4. **Options that take several values swallow a trailing prompt** (`--tools`, `--allowedTools` and `--mcp-config` are
   variadic). The prompt goes right after `-p`, and prompts starting with `-` are rejected.
5. **The bearer token stays off the command line.** The MCP config is written to a 0600 file in the session's working
   directory and passed by path.
6. **Auth failures are results, not crashes.** No credentials gives a normal `result` with `is_error: true`,
   `terminal_reason: api_error` and "Not logged in · Please run /login", exit status 0. `ClaudeCodeBackend` returns it,
   and callers check `isError`.
7. **Split stream-json on LF only.** JSON allows unescaped U+2028/U+2029 in strings, and swift-subprocess's default
   `.lineBreaks` splits on them.
8. **A Claude login belongs to one config directory.** With Crampet's `CLAUDE_CONFIG_DIR`, `claude auth status` says
   `loggedIn: false` even when `~/.claude` is signed in through claude.ai, because Claude Code keys its Keychain entry
   to the directory. `--bare` never reads OAuth. Hence ADR-0012: the user signs in once with
   `ClaudeCodeConfiguration.loginCommand` (Anthropic's own flow), turns run without `--bare`, and isolation still holds
   (row 4 above). We dropped `claude setup-token`: it would make Crampet hold a subscription token, which Anthropic's
   terms rule out.
9. **`system/init` carries what `doctor` needs**: `claude_code_version`, `capabilities` (e.g. `interrupt_receipt_v1`,
   `msg_lifecycle_v1`), `apiKeySource`, `mcp_servers` with status, and `plugins` (O3).

## Decisions taken in S4
- [ADR-0011](../adr/0011-shared-processes-and-http-modules.md) (accepted): shared `Processes` and `HTTP` modules;
  SwiftNIO for HTTP, in the driver too.
- [ADR-0012](../adr/0012-claude-login-in-crampets-config-dir.md) (accepted): agents may use the user's own Claude
  login, made in Crampet's config directory; it amends the authentication part of ADR-0007.
- Crampet-owned `CLAUDE_CONFIG_DIR` and an allow-listed environment for every turn (findings 1–2).
- O2 closed: MCP over in-process HTTP.

## To finish S4
1. Sign in once (browser):
   `CLAUDE_CONFIG_DIR="$HOME/Library/Application Support/Crampet/claude" claude auth login`.
   Alternatively, export `ANTHROPIC_API_KEY`.
2. Run `spikes/04-claude-code/run.sh` (Haiku by default; `--model` to compare).
3. Fill in the "not measured yet" rows from `.build/spike-04/report.md`. Pick `--system-prompt` or
   `--append-system-prompt` from `operator` vs `append-system-prompt`, and record it in 06-agents §3.
4. Go/no-go on ADR-0007 with S5.
