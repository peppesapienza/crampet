# Spike S4 — Claude Code integration

> **Archive.** M0 spike findings, kept for history and not maintained. What was decided is in the ADRs and
> [11-decisions](../11-decisions.md); for how the code works today read the current docs.

Date: 2026-10-03 · Claude Code 2.1.288 · macOS 27 · Xcode 27.0.
Reproduce with `spikes/04-claude-code/run.sh [--model M] [scenario …]`. Output: `.build/spike-04/report.md` and one
`<scenario>.events.txt` per scenario; transcripts land in Crampet's config directory
(`~/Library/Application Support/Crampet/claude/projects/`).
Credentials: `ANTHROPIC_API_KEY` (runs with `--bare`), or else the Claude login of Crampet's config directory
([ADR-0012](../adr/0012-claude-login-in-crampets-config-dir.md)). Without either, `run.sh` runs only `connect` and
prints the one-time sign-in command.

**Outcome: done, all nine scenarios pass** (2026-10-03, Claude login of Crampet's config directory,
`claude-haiku-4-5`; about $0.23 of API-equivalent cost across the full run and the comparison reruns, counted
against the subscription).
- `claude` connects to Crampet's in-process MCP endpoint with no built-in tools, isolated from the user's own setup.
- Every scenario ran on the user's own Claude login. The API-key path (`--bare`) has only run `connect`, without a
  key; run the spike once with `ANTHROPIC_API_KEY` before relying on it.
- stream-json, `--json-schema`, `--resume`, SIGINT and both budget flags behave as `ClaudeCodeCLI` expects.
- This settles O2, ADR-0011 and ADR-0012.
- Recommendation: `--system-prompt` (replace), for control; see finding 12.
- ADR-0007's go/no-go waits for S5.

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
  - `ClaudeCodeCLI` runs one `claude -p` per turn and decodes stream-json into `ClaudeCodeEvent`s. Cancelling the
    task sends SIGINT, keeps the final result, and sends SIGTERM after a grace period.
  - `ClaudeCodeCLI.Turn` builds the arguments.
  - `ClaudeCodeCLI.Configuration` holds the executable, Crampet's `CLAUDE_CONFIG_DIR`, the authentication (`.api` or
    `.claudeLogin`) and the environment allow-list.
  - `ClaudeCodeCLI.loginStatus()` reads `claude auth status`.
- **Harness** `spikes/04-claude-code`: placeholder `observe`/`tap`/`finish` tools over a two-screen app, and nine scenarios: `connect`,
  `operator`, `append-system-prompt`, `builtins-denied`, `structured`, `resume`, `interrupt`, `max-turns`,
  `max-budget`.
- Tests: `ProcessesTests` (17), `HTTPTests` (5), `AgentToolsTests` (4), `AgentsTests` (19, against a fake `claude` that
  replays stream-json), on top of the existing suites. The DeviceIOS E2E suite and spike S1 pass on the NIO driver.

## Results

| Question | Answer | Evidence |
|---|---|---|
| Can the MCP Swift SDK serve HTTP in-process? | **Yes.** `StatelessHTTPServerTransport` (0.12.1) on `CrampetHTTP`. The stdio shim isn't needed (O2 closed) | `AgentToolServerTests` with the SDK's client; `connect` |
| Does `--mcp-config` (HTTP + bearer header) connect? | **Yes**, with and without `--bare`: `mcp_servers: [{name: crampet, status: connected}]`, tools `mcp__crampet__{finish,observe,tap}`. Every tool call the model made reached our server | `connect`, `operator` ✅ |
| Are built-in tools off? | **Yes**, with `--tools ""`: `system/init.tools` lists only the MCP tools. Asked to run `ls /`, the model replied CANNOT, with no tool calls and no permission denials | `connect`, `builtins-denied` ✅ |
| Is the user's setup kept out? | **Yes**, with Crampet's `CLAUDE_CONFIG_DIR` and an allow-listed environment: `system/init` lists only Claude Code's built-in plugins, also without `--bare` | `connect` ✅; findings 1–2 |
| Auth without an API key? | **Yes**: the user's own Claude login, made once in Crampet's config directory; all scenarios ran on it | every scenario; finding 8, [ADR-0012](../adr/0012-claude-login-in-crampets-config-dir.md) |
| A device-style turn | observe → tap e2 → observe → finish: 6 turns, ~10 s, $0.009–0.015 on Haiku | `operator` ✅ (2 runs) |
| `--json-schema` with stream-json | **Yes**: `structured_output` is in the `result` line (`{"answer":42}`; `result` repeats it as text). 2 turns | `structured` ✅ |
| `--resume` with our `--session-id` | **Yes**: the first turn uses our id, the resumed turn remembers and keeps it, and earlier context is read from cache (6.8k tokens). Transcript at `<config>/projects/<cwd-slug>/<id>.jsonl` | `resume` ✅ |
| SIGINT | Stops **0.9 s** after the signal; Claude Code still reports a `result` (`error_during_execution`, `is_error: true`, empty text) **with the cost** ($0.0042) | `interrupt` ✅ |
| `--max-turns 3` | Stops after 3 tool calls with `error_max_turns` (`num_turns` 4) | `max-turns` ✅ |
| `--max-budget-usd 0.01` | Stops with `error_max_budget_usd` at **$0.0113**: the cap is checked between API calls, so it can overshoot by one call | `max-budget` ✅ |
| `--system-prompt` vs `--append-system-prompt` | Same behaviour on a working task (6 turns, same 4 calls, both runs). Replace: ~1.8k input tokens per call, none cached, $0.0145. Append: ~8k per call, almost all cache reads, $0.009–0.013 | `operator` vs `append-system-prompt`; finding 12 |
| Driver on NIO | E2E suite and S1 pass: 0 wrong-target taps, tap median 470 ms (S1: 468), cold start 10.7 s (S1: 12.2). A clean driver build goes from 26 s to 49 s | `CRAMPET_E2E=1 swift test`, `spikes/01-driver/run.sh` |

## Findings
1. **`--bare` doesn't keep the user's setup out.** In 2.1.288 it skips hooks (from settings and plugins), LSP,
   CLAUDE.md discovery, auto-memory and keychain reads. It still loads the user's plugins, skills and agents: a
   marketplace hooks plugin showed up in `system/init`. **Decision:** `ClaudeCodeCLI` always sets `CLAUDE_CONFIG_DIR`
   to a Crampet-owned directory (`~/Library/Application Support/Crampet/claude`; in CI, a workspace directory). With it
   only Claude Code's built-ins remain, and transcripts land at `<config>/projects/<cwd-slug>/<session-id>.jsonl`.
2. **The environment must not be inherited.** A `claude` started by a process that itself runs under Claude Code
   inherits its `ANTHROPIC_BASE_URL` (the host's API proxy), messaging socket and token, account and session ids, and
   `CLAUDECODE`. `ClaudeCodeCLI` passes only an allow-list (`PATH`, `HOME`, `TMPDIR`, user, shell, locale, proxy
   and CA variables) plus the credentials and `CLAUDE_CONFIG_DIR`.
3. **Without closed stdin, `claude -p` waits 3 s and prints a warning on stdout**, inside the JSON stream.
   `startStreaming` gives the child no stdin, and the decoder tolerates non-JSON lines (`.other`).
4. **Options that take several values swallow a trailing prompt** (`--tools`, `--allowedTools` and `--mcp-config` are
   variadic). The prompt goes right after `-p`, and prompts starting with `-` are rejected.
5. **The bearer token stays off the command line.** The MCP config is written to a 0600 file in the session's working
   directory and passed by path.
6. **Auth failures are results, not crashes.** No credentials gives a normal `result` with `is_error: true`,
   `terminal_reason: api_error` and "Not logged in · Please run /login", exit status 0. `ClaudeCodeCLI` returns it,
   and callers check `isError`.
7. **Split stream-json on LF only.** JSON allows unescaped U+2028/U+2029 in strings, and swift-subprocess's default
   `.lineBreaks` splits on them.
8. **A Claude login belongs to one config directory.** With Crampet's `CLAUDE_CONFIG_DIR`, `claude auth status` says
   `loggedIn: false` even when `~/.claude` is signed in through claude.ai, because Claude Code keys its Keychain entry
   to the directory. `--bare` never reads OAuth. Hence ADR-0012: the user signs in once with
   `ClaudeCodeCLI.Configuration.loginCommand` (Anthropic's own flow), turns run without `--bare`, and isolation still holds
   (row 4 above). We dropped `claude setup-token`: it would make Crampet hold a subscription token, which Anthropic's
   terms rule out.
9. **`system/init` carries what `doctor` needs**: `claude_code_version`, `capabilities` (e.g. `interrupt_receipt_v1`,
   `msg_lifecycle_v1`), `apiKeySource`, `mcp_servers` with status, and `plugins` (O3).
10. **Claude Code finds its Keychain login through `USER`.** With only `PATH` and `HOME`, `claude auth status` says
    `loggedIn: false` for a directory that is signed in. The backend's allow-list keeps `USER` and `LOGNAME`.
11. **When the screen doesn't change, the agent says so instead of claiming success.** In the first run the placeholder
    app ignored taps. The agent retried (3 taps with `--system-prompt`, 10 with `--append-system-prompt`), then called
    `finish` reporting that the screen hadn't changed. That's the behaviour healing needs. The budget guards in the
    tool layer, not the model's patience, have to bound the retries.
12. **`--system-prompt` (replace) is the recommendation**, for all roles. On a working task both variants behaved the
    same. Appending was slightly cheaper on Haiku, because Claude Code's default prompt (~6–8k tokens of
    coding-assistant instructions) is cached, while our short replacement (~1.8k tokens per call) wasn't cached at
    all (probably below the model's minimum cacheable length).
    - Replace anyway: the agents' behaviour then depends only on Crampet's prompts, not on a prompt written for a
      coding assistant with tools our roles don't have, which can also change between Claude Code versions.
      Reproducible evals need that.
    - Revisit the cost in S5 with the real Operator prompt, the full tool set and the default model (Opus). The choice
      is one enum case (`ClaudeCodeCLI.Turn.SystemPrompt`).
    - Structured roles too: without a system prompt, `structured` paid a 7.5k-token cache write for the default prompt.

## Decisions taken in S4
- [ADR-0011](../adr/0011-shared-processes-and-http-modules.md) (accepted): shared `Processes` and `HTTP` modules;
  SwiftNIO for HTTP, in the driver too.
- [ADR-0012](../adr/0012-claude-login-in-crampets-config-dir.md) (accepted): agents may use the user's own Claude
  login, made in Crampet's config directory; it amends the authentication part of ADR-0007.
- `--system-prompt` (replace) for every role (finding 12).
- Crampet-owned `CLAUDE_CONFIG_DIR` and an allow-listed environment for every turn (findings 1–2).
- O2 closed: MCP over in-process HTTP.

## Next
- S5: the Operator on the fixture through real device tools, on the default model. Measure turns, $, wall-clock and
  failure modes; check prompt caching with the real `--system-prompt`; then go/no-go on ADR-0007.
- M1 `doctor`: `ClaudeCodeCLI.loginStatus()` plus `system/init` checks (version, capabilities, MCP connected), and the
  sign-in command when there's no API key and no login.
