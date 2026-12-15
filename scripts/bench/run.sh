#!/usr/bin/env bash
# Benchmarks Crampet against Maestro and agent-device on fixtures/sample-ios-app (docs/benchmarks/).
# Run tools one at a time on your own simulator: one XCUITest session per simulator.
#
#   scripts/bench/run.sh --device <udid> --category flows                  # every tool, n=10
#   scripts/bench/run.sh --device <udid> --tool crampet,maestro --category coldstart,actions --n 10
#   scripts/bench/run.sh --device <udid> --category resilience --journeys sign-in,delete-card
#   scripts/bench/run.sh --env > docs/benchmarks/<date>/environment.md     # the versions
#   scripts/bench/run.sh --summarize docs/benchmarks/<date>                # the tables
#
# Categories: coldstart, actions, flows, resources, resilience, authoring (spends LLM
# credits), authored.
# Results append to --out (default docs/benchmarks/<today>/raw/<category>.ndjson); logs and scratch
# copies go to .build/bench/. Needs fixtures/sample-ios-app/.crampet/env/local.env, `maestro` and
# `agent-device` on PATH (docs/benchmarks/README.md), and a release `crampet` (--crampet-bin, or
# $CARGO_TARGET_DIR/release/crampet, or target/release/crampet).
set -euo pipefail

root="$(cd "$(dirname "$0")/../.." && pwd)"
out="$root/docs/benchmarks/$(date +%Y-%m-%d)"
target="${CARGO_TARGET_DIR:-$root/target}"
args=()
while [[ $# -gt 0 ]]; do
  case "$1" in
    --env) exec "$root/scripts/bench/environment.sh" ;;
    --summarize) exec python3 "$root/scripts/bench/bench.py" summarize --out "${2:?--summarize needs a folder}" ;;
    --out) out="${2:?--out needs a folder}"; shift 2 ;;
    -h | --help) sed -n '2,16p' "$0" | sed 's/^# \{0,1\}//'; exit 0 ;;
    *) args+=("$1"); shift ;;
  esac
done

[[ -f "$root/fixtures/sample-ios-app/.crampet/env/local.env" ]] || {
  echo "error: fixtures/sample-ios-app/.crampet/env/local.env is missing (TEST_USER_EMAIL, SECRET_TEST_USER_PASSWORD)" >&2
  exit 2
}
export MAESTRO_CLI_NO_ANALYTICS=1 MAESTRO_CLI_ANALYSIS_NOTIFICATION_DISABLED=true
export AGENT_DEVICE_NO_UPDATE_NOTIFIER=1 HOMEBREW_NO_ANALYTICS=1

exec python3 "$root/scripts/bench/bench.py" run --out "$out" \
  --crampet-bin "$target/release/crampet" "${args[@]}"
