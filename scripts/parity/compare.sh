#!/usr/bin/env bash
# Measures a crampet binary against the Swift baseline in contracts/baseline/ (#291): reruns the
# CLI cases (and, with --e2e, the soak) with it and diffs. See contracts/baseline/README.md.
#
#   scripts/parity/compare.sh --cli target/debug/crampet
#   scripts/parity/compare.sh --cli <crampet> --e2e --device-id <udid> [--runs 20]
#   scripts/parity/compare.sh --cli <crampet> --out <dir>    # keep the outputs (default .build/parity/compare)
#
# Exits 0 when nothing differs, 1 on a difference, 2 when it couldn't compare. Times compare within
# a tolerance: a median is a difference only when it's slower than the baseline's by more than
# 20% and 1 s; faster is reported, not failed. Failed soak runs are allowed up to the baseline's
# rate plus one, and each is listed.
set -uo pipefail

here="$(cd "$(dirname "$0")" && pwd)"
# shellcheck source=lib.sh
source "$here/lib.sh"

# The tolerance for medians: slower by more than this percentage and this many ms is a difference.
tolerance_pct=20
tolerance_ms=1000

cli=""
e2e=0
runs=""
device=""
out=""
while [[ $# -gt 0 ]]; do
  case "$1" in
    --cli) cli="${2:?--cli needs a path}"; shift 2 ;;
    --e2e) e2e=1; shift ;;
    --runs) runs="${2:?--runs needs a number}"; shift 2 ;;
    --device-id) device="${2:?--device-id needs a udid}"; shift 2 ;;
    --out) out="${2:?--out needs a folder}"; shift 2 ;;
    -h | --help) sed -n '2,12p' "$0" | sed 's/^# \{0,1\}//'; exit 0 ;;
    *) echo "error: unknown option '$1' (see --help)" >&2; exit 2 ;;
  esac
done
[[ -n "$cli" ]] || { echo "error: pass --cli <path to a crampet binary>" >&2; exit 2; }
[[ -x "$cli" ]] || { echo "error: --cli $cli isn't an executable" >&2; exit 2; }
cli="$(cd "$(dirname "$cli")" && pwd)/$(basename "$cli")"
if ((e2e)) && [[ -z "$device" ]]; then
  echo "error: --e2e needs --device-id <udid>: a simulator no other session uses" >&2
  exit 2
fi
[[ -d "$parity_baseline/cli" ]] || { echo "error: no baseline in $parity_baseline" >&2; exit 2; }
out="${out:-$parity_root/.build/parity/compare}"
rm -rf "$out"
mkdir -p "$out"

differences=0
pass() { printf 'PASS  %s\n' "$*"; }
diff_() { printf 'DIFF  %s\n' "$*"; differences=$((differences + 1)); }
note() { printf 'NOTE  %s\n' "$*"; }

# Golden files: the tree still holds what the baseline was captured from. A difference here means
# the baseline is stale (regenerate it), not that the binary is wrong.
parity_golden >"$out/golden.tsv"
if diff -u "$parity_baseline/golden.tsv" "$out/golden.tsv" >"$out/golden.diff"; then
  pass "golden files: $(($(wc -l <"$out/golden.tsv") - 1)) unchanged"
else
  diff_ "golden files changed since the baseline (stale baseline?): $out/golden.diff"
fi

# The CLI: the same cases, and the same set of commands (a missing or extra subcommand shows as a
# help case the baseline doesn't have).
parity_help_cases "$cli" >"$out/help-cases.tsv"
if diff -u <(grep '^help' "$parity_baseline/cli/cases.tsv" | grep -v '^help-via-' | sort) \
  <(sort "$out/help-cases.tsv") >"$out/commands.diff"; then
  pass "commands: the same $(wc -l <"$out/help-cases.tsv" | tr -d ' ') help pages"
else
  diff_ "commands differ: $out/commands.diff"
fi
parity_capture_cli "$cli" "$parity_baseline/cli/cases.tsv" "$out/cli"
cases=0
failed=0
while IFS=$'\t' read -r name _; do
  cases=$((cases + 1))
  if ! diff -u "$parity_baseline/cli/cases/$name.txt" "$out/cli/$name.txt" >"$out/cli/$name.diff"; then
    diff_ "cli $name: $out/cli/$name.diff"
    failed=$((failed + 1))
  else
    rm "$out/cli/$name.diff"
  fi
done <"$parity_baseline/cli/cases.tsv"
((failed)) || pass "cli: $cases cases identical"

# A median ($2 in the candidate, $3 in the baseline, $4 the unit: s or ms) against the tolerance.
check_median() {
  local what="$1" now="$2" then_="$3" unit="$4" slack=$tolerance_ms
  [[ "$unit" == s ]] && slack=$((tolerance_ms / 1000))
  local verdict
  verdict="$(awk -v n="$now" -v b="$then_" -v p="$tolerance_pct" -v s="$slack" 'BEGIN {
    over = n - b; limit = b * p / 100; if (limit < s) limit = s
    if (over > limit) print "slower"; else if (-over > limit) print "faster"; else print "ok" }')"
  case "$verdict" in
    ok) pass "$what: median $now $unit (baseline $then_ $unit)" ;;
    faster) note "$what: median $now $unit, faster than the baseline's $then_ $unit" ;;
    slower) diff_ "$what: median $now $unit, slower than the baseline's $then_ $unit by more than $tolerance_pct%" ;;
  esac
}

if ((e2e)); then
  base="$parity_baseline/run"
  [[ -f "$base/summary.tsv" ]] || { echo "error: the baseline has no run path" >&2; exit 2; }
  value() { awk -F'\t' -v k="$1" '$1 == k { print $2 }' "$2"; }
  runs="${runs:-$(value runs "$base/summary.tsv")}"
  echo "running the soak (${runs} runs on ${device})…"
  parity_capture_run "$cli" "$runs" "$device" "$out/run-work" "$out/run" >"$out/soak.log" 2>&1 || {
    echo "error: the soak didn't complete; see $out/soak.log" >&2
    exit 2
  }
  now="$out/run/summary.tsv"
  # Failed runs: no more than the baseline's rate over as many runs, plus one, since a loaded Mac
  # breaks a run now and then (a `simctl launch` timeout). Each one is listed for a human to read.
  allowed="$(awk -v r="$(value runs "$now")" -v bp="$(value passed "$base/summary.tsv")" \
    -v br="$(value runs "$base/summary.tsv")" 'BEGIN { printf "%d", (br - bp) * r / br + 1 }')"
  failures=$(($(value runs "$now") - $(value passed "$now")))
  if ((failures <= allowed)); then
    pass "soak: $(value passed "$now")/$(value runs "$now") runs passed (baseline $(value passed "$base/summary.tsv")/$(value runs "$base/summary.tsv"), up to $allowed failed allowed)"
  else
    diff_ "soak: $(value passed "$now")/$(value runs "$now") runs passed (baseline $(value passed "$base/summary.tsv")/$(value runs "$base/summary.tsv"), up to $allowed failed allowed): $out/run/soak.tsv"
  fi
  while IFS=$'\t' read -r run code _; do
    ((code == 0)) || note "soak: run $run exited $code: $out/run-work/soak/run-$run.log"
  done <"$out/run/soak.tsv"
  if [[ "$(value same_shape "$now")" == "$(value passed "$now")" ]]; then
    pass "soak: every passed run wrote the same shape"
  else
    diff_ "soak: only $(value same_shape "$now")/$(value passed "$now") passed runs wrote the first one's shape: $out/run-work/shape-*.txt"
  fi
  for file in shape report; do
    if diff -u "$base/$file.txt" "$out/run/$file.txt" >"$out/run/$file.diff"; then
      pass "run $file identical"
    else
      diff_ "run $file: $out/run/$file.diff"
    fi
  done
  check_median "run wall time" "$(value wall_s_median "$now")" "$(value wall_s_median "$base/summary.tsv")" s
  if ! diff <(cut -f1 "$base/flows.tsv") <(cut -f1 "$out/run/flows.tsv") >/dev/null; then
    diff_ "the flows that ran differ: $out/run/flows.tsv"
  fi
  while IFS=$'\t' read -r flow _ _ median _; do
    [[ "$flow" == flow ]] && continue
    before="$(awk -F'\t' -v f="$flow" '$1 == f { print $4 }' "$base/flows.tsv")"
    [[ -n "$before" ]] && check_median "flow $flow" "$median" "$before" ms
  done <"$out/run/flows.tsv"
fi

echo
if ((differences)); then
  echo "$differences difference(s); outputs in $out"
  exit 1
fi
echo "no differences; outputs in $out"
