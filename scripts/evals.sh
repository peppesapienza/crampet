#!/usr/bin/env bash
# Runs the authoring evals (docs/06-agents.md §6) on the fixture with the real `claude` and
# writes the report to .build/evals/authoring-<time>/ (report.json, report.md, the saved flows).
# It spends your Claude subscription or API credits: a few dollars at most for the whole set.
#
#   scripts/evals.sh --device <udid>               # every intent, on your own simulator
#   scripts/evals.sh --device <udid> --model opus  # every role on another model (D12)
#   scripts/evals.sh --device <udid> --intents otp,sign-in
set -euo pipefail

while [[ $# -gt 0 ]]; do
  case "$1" in
    --device) export CRAMPET_E2E_DEVICE_ID="${2:?--device needs a simulator udid}"; shift 2 ;;
    --model) export CRAMPET_EVAL_MODEL="${2:?--model needs an alias or a model id}"; shift 2 ;;
    --intents) export CRAMPET_EVAL_INTENTS="${2:?--intents needs ids, comma-separated}"; shift 2 ;;
    -h | --help) sed -n '2,8p' "$0" | sed 's/^# \{0,1\}//'; exit 0 ;;
    *) echo "error: unknown option '$1' (see --help)" >&2; exit 2 ;;
  esac
done

cd "$(dirname "$0")/.."
CRAMPET_EVALS=1 cargo nextest run -p crampet-engine --test e2e evals::authoring_evals --run-ignored only \
  --no-capture
