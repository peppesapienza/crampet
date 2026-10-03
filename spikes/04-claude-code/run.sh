#!/usr/bin/env bash
# Spike S4: Claude Code integration, through ClaudeCodeBackend and placeholder MCP tools.
#
#   spikes/04-claude-code/run.sh                       # every scenario (claude-haiku-4-5)
#   spikes/04-claude-code/run.sh connect               # just the MCP connection (no API key needed)
#   spikes/04-claude-code/run.sh --model claude-opus-5 operator interrupt
#
# Needs credentials for every scenario but `connect`: ANTHROPIC_API_KEY (as shipped, --bare), or for local
# development CLAUDE_CODE_OAUTH_TOKEN from `claude setup-token` (your own subscription, no --bare). Scenarios: connect, operator,
# append-system-prompt, builtins-denied, structured, resume, interrupt, max-turns, max-budget.
# Output: .build/spike-04/ (report.md, <scenario>.events.txt, claude-config/ with transcripts)
set -euo pipefail
exec swift run --package-path "$(dirname "$0")" -c release claude-code-spike run "$@"
