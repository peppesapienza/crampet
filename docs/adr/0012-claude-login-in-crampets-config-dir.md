# 0012 — Agents may use the user's own Claude login, made in Crampet's config directory
Status: Accepted; config directory amended by [0017](0017-own-claude-login-by-default.md) · Date: 2026-10-03 · Amends the authentication part of [ADR-0007](0007-claude-code-agent-backend.md)

## Context
ADR-0007 ruled out Claude subscription login. It relied on the Agent SDK overview: Anthropic doesn't let third-party
developers offer claude.ai login. Anthropic's [legal and compliance page](https://code.claude.com/docs/en/legal-and-compliance)
(read 2026-10-03) draws the line more precisely:
- **Not permitted:** offering Claude.ai login *in your own application*, routing requests through Free/Pro/Max
  credentials on behalf of users, and collecting, storing or intermediating Claude.ai credentials or session tokens.
  Sign-in must complete through Anthropic's own flow.
- **Permitted:** an end user "signing in to the unmodified Claude Code binary with their own Claude subscription",
  including where a platform hosts Claude Code. Each end user authenticates with their own credentials, and usage is
  billed to them. Pro/Max limits "assume ordinary, individual usage of Claude Code and the Agent SDK".

Comparable harnesses work this way: [T3 Code](https://github.com/pingdotgg/t3code) asks users to install Claude Code and
run `claude auth login`, then drives it with their subscription.

Technical facts (S4, Claude Code 2.1.288):
- `--bare` never reads OAuth, so a login means running without it.
- `--bare` doesn't keep out the user's plugins, skills and agents anyway. Crampet's own `CLAUDE_CONFIG_DIR` does,
  with or without `--bare`.
- Claude Code keys its Keychain entry to `CLAUDE_CONFIG_DIR`, so a login made with Crampet's directory is separate from
  the user's `~/.claude` one.
- `claude setup-token` would work too, but then Crampet would hold a subscription token, which is the "store or
  intermediate" case.

## Decision
`ClaudeCodeCLI.Configuration.Authentication` has two kinds of case:
- **`.apiKey`** and **`.cloudProvider`**: an Anthropic API key (Keychain / `ANTHROPIC_API_KEY`), or Bedrock/Vertex
  variables, run with `--bare`.
- **`.claudeLogin`**: the user's own Claude subscription (or Console account). The user signs in once with
  `CLAUDE_CONFIG_DIR=<Crampet's dir> claude auth login`, which is Anthropic's own browser flow. Crampet may *start*
  that command (from `doctor` or the app's settings) but never reads, copies or stores the token: Claude Code keeps it
  in its own Keychain entry. Turns run without `--bare`; isolation comes from Crampet's `CLAUDE_CONFIG_DIR`, the
  allow-listed environment, `--strict-mcp-config` and `--tools ""`. `ClaudeCodeCLI.loginStatus()` reads
  `claude auth status` so `doctor` and the app can show whether a login exists.
  *(Superseded by [ADR-0017](0017-own-claude-login-by-default.md): agents use the user's `~/.claude` login by
  default; Crampet's directory is one choice of custom directory.)*

Choice: an API key if one is configured, else the Claude login. *(Superseded by
[ADR-0017](0017-own-claude-login-by-default.md): the agent variables, then the Keychain key, then the login.)* CI uses an API key (or Bedrock/Vertex).
Crampet never builds its own Claude sign-in UI, never uses `claude setup-token` tokens, and never shares one
user's login with another.

## Alternatives considered
- **Reuse the user's `~/.claude` login** (what T3 Code does): zero setup. But without `--bare` the user's hooks would
  run inside Crampet's agents, and their CLAUDE.md, settings and plugins would load. T3 Code is a front end for the
  user's own coding agent, so that's a feature there; Crampet's device agents should behave the same on every machine.
  *(Superseded by [ADR-0017](0017-own-claude-login-by-default.md), which chooses this as the default.)*
- **`claude setup-token` → `CLAUDE_CODE_OAUTH_TOKEN`**: works, but Crampet would hold a subscription token (briefly
  implemented in S4, then removed).
- **API key only** (ADR-0007 as written): simplest policy-wise, but every user needs a Console account and pays per
  token even with a Claude plan.

## Consequences
+ Individual users can run the agents on their Claude plan, with no API key.
+ Crampet never handles Claude credentials; sign-in stays in Claude Code.
− One extra sign-in: Crampet's directory is separate from the user's normal `claude` login. *(Superseded by
  [ADR-0017](0017-own-claude-login-by-default.md): none by default.)*
− Without `--bare`, startup does a bit more work, and Claude Code's built-in plugins and managed settings still apply.
− Subscription limits and billing apply. Reports say programmatic subscription use draws on a separate "Agent SDK
  credit" since 2026-06-15 (not confirmed on an Anthropic page).
− Anthropic may change the policy or enforce it without notice; the `.apiKey` path stays first-class.

## Validation
- ✅ All nine S4 scenarios pass with `.claudeLogin` (2026-10-03). With `.apiKey`, only `connect` has run (under
  `--bare`, without a key); run the spike once with `ANTHROPIC_API_KEY` before relying on that path.
- ✅ `system/init` lists only Claude Code's built-in plugins under `.claudeLogin`, without `--bare` (S4, 2026-10-03).
- ✅ `doctor` (M1, #15) reports the login state and prints the sign-in command.
- ⚠️ S5 (2026-10-04): a day after signing in, the logins of both Crampet's directory and `~/.claude` failed with "OAuth
  session expired and could not be refreshed", while `claude auth status` still said `loggedIn: true`. A fresh
  `claude auth login` fixed it; the cause is unknown. So `doctor` and the app must check the login with a real,
  minimal request, and offer to sign in again. `doctor` does (`ClaudeCodeCLI.checkAuthentication()`, #15).
