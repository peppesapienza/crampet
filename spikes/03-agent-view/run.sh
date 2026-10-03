#!/usr/bin/env bash
# Spike S3: render the agent view of fixture screens and measure its size in tokens.
#
#   spikes/03-agent-view/run.sh
#   spikes/03-agent-view/run.sh --device-name "iPhone 17 Pro"
#   spikes/03-agent-view/run.sh --count-only     # recount the saved views, no simulator
#
# Tokens are counted through Claude Code (`claude -p`; `--bare` when ANTHROPIC_API_KEY is set,
# otherwise its login), else estimated as characters ÷ 2.
# Output: .build/spike-03/ (report.md, <screen>.txt, <screen>.json)
set -euo pipefail
exec swift run --package-path "$(dirname "$0")" -c release agent-view-spike "$@"
