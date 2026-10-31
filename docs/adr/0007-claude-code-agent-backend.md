# 0007 — Agents run on Claude Code headless (API key) with Crampet MCP tools
Status: Accepted · Date: 2026-09-26 · Authentication amended by [0012](0012-claude-login-in-crampets-config-dir.md) and [0017](0017-own-claude-login-by-default.md)

## Context
There's no official Anthropic SDK for Swift. Anthropic's docs recommend driving the Claude Code agent loop from
other languages by running `claude -p` as a subprocess. Device agents need a closed tool set, per-call trace
capture, secret indirection and guards. The phase-2 code agent needs repository read/search/edit.

## Decision
- `AgentBackend` protocol, v1 implementation `ClaudeCodeCLI`: spawn
  `claude --bare -p … --output-format stream-json` on every turn (with `--json-schema` for structured roles), with
  `--resume` for multi-turn.
- Device tools are served by `AgentTools` (module `CrampetAgentTools`) (in-process streamable HTTP on 127.0.0.1 with a per-session token), passed
  via `--mcp-config`. Device roles allow only `mcp__crampet__*` and run with `--permission-mode dontAsk` in an empty scratch cwd.
- The Code surgeon (phase 2) allows Claude Code's Read/Grep/Glob, then Edit, inside a **git worktree** of the app repo.
- **Auth: API key** (Keychain / `ANTHROPIC_API_KEY`) or Bedrock/Vertex creds. Claude.ai subscription login is not
  used: Anthropic doesn't allow third-party products to offer it without approval, and `--bare` doesn't read it.

## Alternatives considered
- **Direct Messages API from Swift** (URLSession + own tool loop): full control of caching and latency, no CLI dependency,
  but more code and no free code agent. Kept as a possible `MessagesAPIBackend`.
- **Claude Code with subscription login**: not permitted for a distributed product without Anthropic approval.
- **agent-device MCP attached directly to Claude**: no Node allowed (ADR-0001), and no fingerprint capture or secret indirection.

## Consequences
+ No LLM client or agent loop to write; compaction, retries and sessions included; the phase-2 agent is nearly free.
+ `crampet mcp` becomes a reusable product surface for any MCP client.
− Users must install Claude Code (checked by `doctor`); stream-json can change between versions (feature-detect via
  `system/init.capabilities`, pin a minimum version).
− Process startup per turn (seconds); less control over caching and per-call parameters.
− Guards must hold even if the model misbehaves, so they live in `AgentTools`, not in prompts.

## Validation
S4/S5: HTTP MCP connects under `--bare`; built-ins are denied; `--resume` works; cost is reported; the Operator completes
the fixture login flow within budget.

**Result: go** (2026-10-04). All of the above held:
- [S4](../spikes/04-claude-code.md): MCP connects, built-ins are off, `--resume`, `--json-schema`, SIGINT and the
  budget flags work.
- [S5](../spikes/05-agent-loop.md): the Operator signed in and opened Settings 15/15 times; Sonnet took 10 turns,
  ~$0.026 and ~24 s.
