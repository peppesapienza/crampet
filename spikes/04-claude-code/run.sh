#!/usr/bin/env bash
# Spike S4: Claude Code integration, through ClaudeCodeBackend and placeholder MCP tools.
#
#   spikes/04-claude-code/run.sh                       # every scenario (claude-haiku-4-5)
#   spikes/04-claude-code/run.sh connect               # just the MCP connection (no API key needed)
#   spikes/04-claude-code/run.sh --model claude-opus-5 operator interrupt
#
# Needs credentials for every scenario but `connect`: ANTHROPIC_API_KEY (--bare), or else the Claude login of
# Crampet's config directory (~/Library/Application Support/Crampet/claude). Without either, it prints the one-time
# `claude auth login` command to run. Scenarios: connect, operator,
# append-system-prompt, builtins-denied, structured, resume, interrupt, max-turns, max-budget.
# Output: .build/spike-04/ (report.md, <scenario>.events.txt); transcripts in Crampet's config directory.
set -euo pipefail
exec swift run --package-path "$(dirname "$0")" -c release claude-code-spike run "$@"
