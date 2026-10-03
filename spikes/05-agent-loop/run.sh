#!/usr/bin/env bash
# Spike S5: the Operator signs in to the fixture app and opens Settings, through Crampet's device
# tools (MCP) and ClaudeCodeBackend, on a simulator.
#
#   spikes/05-agent-loop/run.sh                          # 5 runs, claude-haiku-4-5
#   spikes/05-agent-loop/run.sh --runs 3 --model claude-opus-5
#   spikes/05-agent-loop/run.sh --headless               # no device viewer
#
# Credentials: ANTHROPIC_API_KEY (--bare), or else the Claude login of Crampet's config directory
# (sign in once with the `claude auth login` command the spike prints).
# Output: .build/spike-05/ (report.md, run-N.events.txt, run-N.png)
set -euo pipefail
exec swift run --package-path "$(dirname "$0")" -c release agent-loop-spike "$@"
