#!/usr/bin/env bash
# Runs the healing evals (docs/07-healing.md, Evals) on the fixture with the real `claude` and
# writes the report to .build/evals/heal-<time>/ (report.json, report.md, each proposal's folder).
# It spends your Claude subscription or API credits. It fails when a bug variant gets a proposal.
#
#   scripts/heal-evals.sh --device <udid>                  # every variant, 5 times each
#   scripts/heal-evals.sh --device <udid> --runs 1         # every variant once
#   scripts/heal-evals.sh --device <udid> --variant drift-interstitial
#   scripts/heal-evals.sh --device <udid> --max-cost 5     # stop once 5 dollars are spent
set -euo pipefail

while [[ $# -gt 0 ]]; do
  case "$1" in
    --device) export CRAMPET_E2E_DEVICE_ID="${2:?--device needs a simulator udid}"; shift 2 ;;
    --runs) export CRAMPET_EVAL_RUNS="${2:?--runs needs a number}"; shift 2 ;;
    --variant) export CRAMPET_EVAL_VARIANT="${2:?--variant needs a variant name}"; shift 2 ;;
    --max-cost) export CRAMPET_EVAL_MAX_USD="${2:?--max-cost needs dollars}"; shift 2 ;;
    -h | --help) sed -n '2,9p' "$0" | sed 's/^# \{0,1\}//'; exit 0 ;;
    *) echo "error: unknown option '$1' (see --help)" >&2; exit 2 ;;
  esac
done
: "${CRAMPET_E2E_DEVICE_ID:?--device is required: a simulator that only the eval uses}"

cd "$(dirname "$0")/.."
CRAMPET_EVALS=1 cargo nextest run -p crampet-engine --test e2e heal_evals:: --run-ignored only \
  --no-capture
