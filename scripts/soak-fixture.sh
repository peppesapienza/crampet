#!/usr/bin/env bash
# M1 exit check (#21): runs the sample app's flows through `crampet run` N times in a row and reports
# each run's wall time and outcome, then min/median/max. Builds the CLI once; the runs need a
# simulator and `fixtures/sample-ios-app/.crampet/env/local.env` (see docs/04-flow-format.md).
#
#   scripts/soak-fixture.sh                      # 20 runs; Crampet picks or creates the simulator
#   scripts/soak-fixture.sh --runs 5 --device-id <udid>
#   scripts/soak-fixture.sh --out <dir>          # logs and runs.tsv (default .build/soak)
#   scripts/soak-fixture.sh --cli <crampet>      # this CLI binary, such as the Rust build (default:
#                                                # builds the Swift CLI in apps/cli); see #291
#
# Exits 0 only when every run passed.
set -uo pipefail

runs=20
out=""
device=()
crampet=""
while [[ $# -gt 0 ]]; do
  case "$1" in
    --runs) runs="${2:?--runs needs a number}"; shift 2 ;;
    --device-id) device=(--device-id "${2:?--device-id needs a udid}"); shift 2 ;;
    --cli) crampet="${2:?--cli needs a path}"; shift 2 ;;
    --out) out="${2:?--out needs a folder}"; shift 2 ;;
    -h | --help) sed -n '2,11p' "$0" | sed 's/^# \{0,1\}//'; exit 0 ;;
    *) echo "error: unknown option '$1' (see --help)" >&2; exit 2 ;;
  esac
done

root="$(git rev-parse --show-toplevel)"
fixture="$root/fixtures/sample-ios-app"
out="${out:-$root/.build/soak}"
if [[ ! -f "$fixture/.crampet/env/local.env" ]]; then
  echo "error: $fixture/.crampet/env/local.env is missing (TEST_USER_EMAIL and SECRET_TEST_USER_PASSWORD)" >&2
  exit 2
fi
mkdir -p "$out"

if [[ -z "$crampet" ]]; then
  swift build --package-path "$root/apps/cli" --product crampet >"$out/build.log" 2>&1 || {
    echo "error: the CLI didn't build; see $out/build.log" >&2
    exit 2
  }
  crampet="$(swift build --package-path "$root/apps/cli" --show-bin-path)/crampet"
elif [[ ! -x "$crampet" ]]; then
  echo "error: --cli $crampet isn't an executable" >&2
  exit 2
fi

: >"$out/runs.tsv"
passed=0
for ((i = 1; i <= runs; i++)); do
  start=$SECONDS
  "$crampet" run --project "$fixture" --env local --heal off ${device[@]+"${device[@]}"} \
    >"$out/run-$i.log" 2>&1
  code=$?
  secs=$((SECONDS - start))
  ((code == 0)) && passed=$((passed + 1))
  printf '%s\t%s\t%s\n' "$i" "$code" "$secs" | tee -a "$out/runs.tsv"
done

sorted="$(cut -f3 "$out/runs.tsv" | sort -n)"
median="$(sed -n "$(((runs + 1) / 2))p" <<<"$sorted")"
echo "passed $passed/$runs; seconds min $(head -1 <<<"$sorted") median $median max $(tail -1 <<<"$sorted")"
echo "logs: $out"
((passed == runs))
