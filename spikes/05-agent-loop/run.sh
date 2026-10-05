#!/usr/bin/env bash
# Spike S5: the Operator signs in to the fixture app and opens Settings, through Crampet's device
# tools (MCP) and ClaudeCodeCLI, on a simulator.
#
#   spikes/05-agent-loop/run.sh                          # 5 runs on the Operator's default (latest Sonnet)
#   spikes/05-agent-loop/run.sh --runs 3 --model haiku   # an alias or a full model id
#   spikes/05-agent-loop/run.sh --headless               # no device viewer
#   spikes/05-agent-loop/run.sh --user-config            # your own ~/.claude login and setup (experiment)
#
# Credentials: ANTHROPIC_API_KEY (--bare), or else the Claude login of Crampet's config directory
# (sign in once with the `claude auth login` command the spike prints).
# Output: .build/spike-05/ (report.md, run-N.events.txt, run-N.png)
set -euo pipefail
exec swift run --package-path "$(dirname "$0")" -c release agent-loop-spike "$@"
