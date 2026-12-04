#!/usr/bin/env bash
# Captures the Swift build's behaviour into contracts/baseline/ (#291), the reference the Rust port
# is measured against (docs/13-rust-rebuild.md §8). See contracts/baseline/README.md.
#
#   scripts/parity/capture-baseline.sh                  # tests, CLI surface, golden files
#   scripts/parity/capture-baseline.sh --e2e --device-id <udid> [--runs 20]   # and the run path
#   scripts/parity/capture-baseline.sh --only cli       # one part: tests, cli, golden or run
#   scripts/parity/capture-baseline.sh --cli <crampet>  # a CLI already built (default: builds apps/cli)
#
# The run path needs a simulator of its own (--device-id) and
# fixtures/sample-ios-app/.crampet/env/local.env (any non-empty TEST_USER_EMAIL and
# SECRET_TEST_USER_PASSWORD: the fixture has no backend).
set -uo pipefail

here="$(cd "$(dirname "$0")" && pwd)"
# shellcheck source=lib.sh
source "$here/lib.sh"

cli=""
e2e=0
runs=20
device=""
only=""
while [[ $# -gt 0 ]]; do
  case "$1" in
    --cli) cli="${2:?--cli needs a path}"; shift 2 ;;
    --e2e) e2e=1; shift ;;
    --runs) runs="${2:?--runs needs a number}"; shift 2 ;;
    --device-id) device="${2:?--device-id needs a udid}"; shift 2 ;;
    --only) only="${2:?--only needs tests, cli, golden or run}"; shift 2 ;;
    -h | --help) sed -n '2,13p' "$0" | sed 's/^# \{0,1\}//'; exit 0 ;;
    *) echo "error: unknown option '$1' (see --help)" >&2; exit 2 ;;
  esac
done
[[ "$only" == run ]] && e2e=1
if ((e2e)) && [[ -z "$device" ]]; then
  echo "error: the run path needs --device-id <udid>: a simulator no other session uses" >&2
  exit 2
fi
wants() { [[ -z "$only" || "$only" == "$1" ]]; }

work="$parity_root/.build/parity/capture-${only:-all}"
rm -rf "$work"
mkdir -p "$work" "$parity_baseline"

if [[ -z "$cli" ]] && { wants cli || wants run; }; then
  echo "building the Swift CLI…"
  swift build --package-path "$parity_root/apps/cli" --product crampet >"$work/cli-build.log" 2>&1 || {
    echo "error: the CLI didn't build; see $work/cli-build.log" >&2
    exit 2
  }
  cli="$(swift build --package-path "$parity_root/apps/cli" --show-bin-path)/crampet"
fi

# 1. The test inventory: every @Test of the three packages, with its result on this commit.
if wants tests; then
  reports=()
  for package in packages/core packages/ui apps/cli; do
    name="${package//\//-}"
    echo "testing ${package}…"
    swift test --package-path "$parity_root/$package" --xunit-output "$work/$name.xml" \
      >"$work/$name-test.log" 2>&1
    echo "  exit $? (log: $work/$name-test.log)"
    reports+=("$work/$name-swift-testing.xml")
  done
  rm -rf "$parity_baseline/tests"
  python3 "$here/inventory.py" "$parity_baseline/tests" "${reports[@]}" || exit 2
  column -t "$parity_baseline/tests/summary.tsv"
fi

# 2. The CLI's surface: help for every command, the error cases, inspect over the fixture.
if wants cli; then
  echo "capturing the CLI surface…"
  rm -rf "$parity_baseline/cli"
  mkdir -p "$parity_baseline/cli"
  {
    parity_help_cases "$cli"
    parity_static_cases
  } >"$parity_baseline/cli/cases.tsv"
  parity_capture_cli "$cli" "$parity_baseline/cli/cases.tsv" "$parity_baseline/cli/cases"
  echo "  $(wc -l <"$parity_baseline/cli/cases.tsv" | tr -d ' ') cases"
fi

# 3. Golden files: the inputs the Rust tests read, with their hashes.
if wants golden; then
  echo "hashing the golden files…"
  parity_golden >"$parity_baseline/golden.tsv"
  echo "  $(($(wc -l <"$parity_baseline/golden.tsv") - 1)) files"
fi

# 4. The run path on the simulator: the soak, then the shape of what the runs wrote.
if ((e2e)) && wants run; then
  echo "running the soak (${runs} runs on ${device})…"
  rm -rf "$parity_baseline/run"
  parity_capture_run "$cli" "$runs" "$device" "$work/run" "$parity_baseline/run" || exit 2
  cat "$parity_baseline/run/summary.tsv"
fi

echo "baseline: $parity_baseline"
