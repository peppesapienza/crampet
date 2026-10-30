# 0017 — Agents use the user's own Claude Code login by default, and their own variables
Status: Accepted · Date: 2026-10-30 · Amends the login's config directory in [ADR-0012](0012-claude-login-in-crampets-config-dir.md)

## Context
ADR-0012 lets agents run on the user's Claude login, but only one made in Crampet's own `CLAUDE_CONFIG_DIR`, so
the user's hooks, CLAUDE.md and plugins stay out of the agents. That costs an extra sign-in that most users don't
understand: they're already signed in to `claude`. [T3 Code](https://github.com/pingdotgg/t3code) reads the existing
login and status instead, offers a custom `CLAUDE_CONFIG_DIR` per provider, and lets each provider have its own
environment variables (#197).

Two more gaps:
- The app, opened from the Dock, doesn't inherit the variables a user exports in `~/.zshrc`, so `ANTHROPIC_API_KEY`
  or Bedrock's variables work from the CLI and not from the app.
- `.cloudProvider` (Bedrock, Vertex) exists in `ClaudeCodeCLI.Configuration.Authentication`, but nothing chooses it.

## Decision
- **The login's config directory is the user's own by default.** Agents run without `CLAUDE_CONFIG_DIR`, on whatever
  `claude auth login` made in `~/.claude`. The user can choose another directory (`settings.json`
  `claudeConfigDirectory`, Settings, `crampet auth config-dir`); Crampet's old one,
  `~/Library/Application Support/Crampet/claude`, is the suggested choice for keeping the user's setup out.
  Everything else in ADR-0012 stands: Crampet starts Anthropic's own `claude auth login` / `logout`, never reads,
  copies or stores the token, and never uses `claude setup-token`.
- **Agents get variables of their own.** On top of what the process inherits (the allow-list in 06-agents), a run
  passes:
  1. the agent variables of the user's login shell (`$SHELL -l -i -c env`, read once per process): the auth
     variables Claude Code reads (`ANTHROPIC_API_KEY`, `CLAUDE_CODE_USE_BEDROCK`, `CLAUDE_CODE_USE_VERTEX`, the AWS
     and Google variables they need), never the whole environment;
  2. variables set in Crampet (Settings, `crampet auth env set`): any name but the ones Crampet sets itself
     (`CLAUDE_CONFIG_DIR`, `HOME`, `PATH`, …). Values live in `settings.json`; a secret's value lives in the Keychain
     (`dev.crampet.agent-variable`, account = name) and is never shown or logged. A credential Claude Code reads
     (`ANTHROPIC_API_KEY`, AWS's keys and tokens) is always a secret. Only a run reads secrets, and one that can't be
     read fails it;
  3. the process's own variables of the same kinds, which win: `ANTHROPIC_API_KEY=… crampet run` beats both.
- **Sign-in order:** those variables (Bedrock or Vertex if `CLAUDE_CODE_USE_*` is set, else `ANTHROPIC_API_KEY`),
  then the API key the app saved, then the Claude login. `.cloudProvider` and `.apiKey` stay under `--bare`.
- **The account is shown:** `claude auth status` gives the email and plan, which Settings and `crampet auth status`
  print. It's display only; the test request still decides whether a login works (S5).

## Alternatives considered
- **Keep Crampet's directory the default** (ADR-0012): agents behave the same on every Mac, but every user signs in
  twice and most don't see why. The owner prefers T3 Code's way; the isolated directory stays one click away.
- **Pass the whole login-shell environment:** simplest, but it would hand agents every token a user exports, and a
  parent Claude Code session's `ANTHROPIC_BASE_URL` (06-agents). Only the auth variables, plus what the user sets
  in Crampet by name.
- **Store variables in the project** (`crampet.yaml`, `.crampet/env`): those are the app under test's (D39, D40);
  agent credentials belong to the machine.

## Consequences
+ A user signed in to Claude Code runs agents with no Crampet sign-in.
+ Bedrock, Vertex and gateways (`ANTHROPIC_BASE_URL`) work from the app as from the CLI.
− With `~/.claude`, the user's hooks, CLAUDE.md, settings and plugins load into agent turns that aren't `--bare`
  (`--system-prompt`, `--tools ""` and `--strict-mcp-config` still hold), so agents can behave differently per
  machine, and their transcripts land in the user's `~/.claude/projects`. Settings says so next to the choice.
− Reading the login shell runs the user's shell profile once per process; a broken profile only loses those
  variables (it times out after 5 s).
− Evals and CI must not depend on a developer's `~/.claude`: they use an API key or a chosen directory.

## Validation
- A Mac signed in with plain `claude auth login` passes `crampet doctor`'s agent sign-in with no other setup.
- `ANTHROPIC_API_KEY` exported only in `~/.zshrc` is used by the app opened from the Dock.
- A secret variable set in Settings reaches `claude` and never appears in `events.ndjson`, `doctor` or the UI.
