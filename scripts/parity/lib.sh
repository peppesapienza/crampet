# Shared by capture-baseline.sh and compare.sh (#291): the normaliser, the CLI cases and the run
# shape. Source it; it defines functions and the paths below, and runs nothing.
#
# Windows: this is bash with BSD/GNU-neutral sed, perl and sqlite3. A native Windows run of the
# harness needs a PowerShell (or Rust xtask) equivalent of every function here; see
# contracts/baseline/README.md.

parity_root="$(git rev-parse --show-toplevel)"
parity_baseline="$parity_root/contracts/baseline"
parity_fixture="$parity_root/fixtures/sample-ios-app"
# The fixture's project id, from its crampet.yaml: the machine store keeps its sessions here.
parity_project_id="$(sed -n 's/^  id: //p' "$parity_fixture/.crampet/crampet.yaml")"
# The machine store the CLI writes to: `$CRAMPET_STORE` when set (compare.sh sets a scratch one, so
# a candidate never touches this machine's), else the macOS default the Swift build uses.
parity_store="${CRAMPET_STORE:-$HOME/Library/Application Support/Crampet}"

# Wall-clock seconds with milliseconds (macOS `date` has no %N).
parity_now() { perl -MTime::HiRes=time -e 'printf "%.3f\n", time'; }

# The normaliser: stdin to stdout, replacing what differs per machine or per run. Each rule is a
# placeholder, so a diff shows which kind of value moved:
#   <ROOT>   the checkout ($parity_root), with and without /private
#   <TMP>    the case's scratch folder ($PARITY_TMP, both spellings macOS gives a temp folder)
#   <HOME>   $HOME
#   <UUID>   any 8-4-4-4-12 hex id (session, run, device ids)
#   <TIME>   ISO-8601 timestamps
#   <DUR>    a shown duration: `0.4 s`, `1 min 23.4 s`, `123 ms`
#   <DEVICE> the simulator's name ($PARITY_DEVICE, run reports only)
#   <BUILD>  the app build's short hash a run report shows (`app f49a6137a026`)
# Paths go first, longest first, so a temp folder inside $HOME isn't half-replaced.
parity_normalise() {
  local tmp="${PARITY_TMP:-/nonexistent-parity-tmp}"
  local tmp_real tmp_short
  tmp_real="$(cd "$tmp" 2>/dev/null && pwd -P || echo "$tmp")"
  tmp_short="${tmp_real#/private}"
  ROOT="$parity_root" TMP_REAL="$tmp_real" TMP_SHORT="$tmp_short" PHOME="$HOME" DEVICE="${PARITY_DEVICE:-}" perl -pe '
    BEGIN { @p = (["\Q$ENV{TMP_REAL}\E", "<TMP>"], ["\Q$ENV{TMP_SHORT}\E", "<TMP>"],
                  ["(?:/private)?\Q$ENV{ROOT}\E", "<ROOT>"], ["\Q$ENV{PHOME}\E", "<HOME>"]); }
    for my $r (@p) { s/$r->[0]/$r->[1]/g; }
    s/\b[0-9A-Fa-f]{8}-[0-9A-Fa-f]{4}-[0-9A-Fa-f]{4}-[0-9A-Fa-f]{4}-[0-9A-Fa-f]{12}\b/<UUID>/g;
    s/\b\d{4}-\d\d-\d\dT\d\d:\d\d:\d\d(?:\.\d+)?(?:Z|[+-]\d\d:?\d\d)?/<TIME>/g;
    s/\b(?:\d+ min )?\d+(?:\.\d+)? s\b/<DUR>/g;
    s/\b\d+ ms\b/<DUR>/g;
    s/\Q$ENV{DEVICE}\E/<DEVICE>/g if length $ENV{DEVICE};
    s/\bapp [0-9a-f]{12}\b/app <BUILD>/g;
  '
}

# The CLI cases: `name<TAB>arguments`, run from an empty scratch folder (<TMP>). In the arguments,
# @FIXTURE is the sample app's folder and @TMP the scratch folder. Error cases mirror
# apps/cli/Tests/CLITests; `help-*` cases are added by parity_help_cases from the CLI's own help.
parity_static_cases() {
  cat <<'EOF'
version	--version
unknown-command	nope
unknown-option	--nope
help-via-help-run	help run
run-var-without-value	run --var NAME
run-var-bad-name	run --var 1NAME=x
run-var-empty-name	run --var =x
run-bad-locale	run --locale German
run-bad-heal	run --heal sometimes
run-flow-without-id	run --flow
run-positional	run positional
run-junit-without-path	run --junit
device-bad-locale	device --locale German
device-id-without-udid	device --device-id
device-positional	device positional
author-without-intent	author
author-unknown-role	author x --model healer=opus
author-empty-model	author x --model operator=
run-no-project	run
run-project-missing	run --project @TMP/nope
build-no-project	build
device-no-project	device
author-no-project	author x
env-list-no-project	env list
init-no-xcode-project	init
inspect-no-xcode-project	inspect
inspect-fixture	inspect @FIXTURE
env-list-fixture	env list --project @FIXTURE
env-list-unknown-env	env list --project @FIXTURE --env nope
run-unknown-env	run --project @FIXTURE --env nope
run-unknown-flow	run --project @FIXTURE --flow nope
EOF
}

# `help-<path>	<path> --help` for the root and every subcommand, found by walking each help's
# SUBCOMMANDS section. Commands with side effects on the machine (auth's login and logout) are only
# asked for their help, which is safe.
parity_help_cases() {
  local cli="$1"
  local queue=("") path sub
  while ((${#queue[@]})); do
    path="${queue[0]}"
    queue=("${queue[@]:1}")
    local name="help${path:+-${path// /-}}"
    printf '%s\t%s\n' "$name" "${path:+$path }--help"
    # shellcheck disable=SC2086
    while read -r sub; do
      queue+=("${path:+$path }$sub")
    done < <("$cli" $path --help 2>/dev/null |
      awk '/^SUBCOMMANDS:/ { on = 1; next } on && /^  [a-z]/ { print $1 } on && /^[^ ]/ { on = 0 }')
  done
}

# Runs one case and prints its record: the command, exit code, stdout and stderr, normalised.
parity_run_case() {
  local cli="$1" args="$2"
  local tmp out err code
  tmp="$(mktemp -d)"
  args="${args//@FIXTURE/$parity_fixture}"
  args="${args//@TMP/$tmp}"
  out="$(mktemp)" err="$(mktemp)"
  # Word splitting on purpose: no case argument holds a space. stdin is closed so `device` and
  # `author` can't wait on a prompt; 60 s is a guard, not an expected time.
  # shellcheck disable=SC2086
  (cd "$tmp" && exec perl -e 'alarm 60; exec @ARGV' "$cli" $args </dev/null >"$out" 2>"$err")
  code=$?
  {
    printf '$ crampet %s\n' "$2"
    printf 'exit: %s\n' "$code"
    printf -- '--- stdout\n'
    cat "$out"
    printf -- '--- stderr\n'
    cat "$err"
  } | PARITY_TMP="$tmp" parity_normalise
  rm -rf "$tmp" "$out" "$err"
}

# Writes every case in the cases file ($2) into folder $3, one `<name>.txt` each.
parity_capture_cli() {
  local cli="$1" cases="$2" dir="$3" name args
  mkdir -p "$dir"
  while IFS=$'\t' read -r name args; do
    parity_run_case "$cli" "$args" >"$dir/$name.txt"
  done <"$cases"
}

# The fixture's sessions in the machine store, one id per line.
parity_sessions() {
  ls "$parity_store/projects/$parity_project_id/sessions" 2>/dev/null | sort
}

parity_sqlite() {
  sqlite3 -readonly -separator $'\t' "$parity_store/crampet.sqlite" "$@"
}

# The shape of what run session $1 wrote, normalised: its folder tree, the index's schema and the
# rows it added, and its events' types in order. Values that differ per run (ids, times,
# durations, snapshot ids, sizes) are left out or replaced.
parity_run_shape() {
  local session="$1" folder
  folder="$parity_store/projects/$parity_project_id/sessions/$session"
  echo "# session folder (files, relative)"
  (cd "$folder" && find . -mindepth 1 | LC_ALL=C sort)
  echo
  echo "# events.ndjson: seq and event type"
  jq -r '"\(.seq)\t\(.event | keys[0])"' "$folder/events.ndjson"
  echo
  echo "# index schema"
  sqlite3 -readonly "$parity_store/crampet.sqlite" .schema | grep -v '^CREATE TABLE sqlite_'
  parity_sqlite "SELECT identifier FROM grdb_migrations ORDER BY identifier" | sed 's/^/migration\t/'
  echo
  echo "# index rows for the run"
  local run
  run="$(parity_sqlite "SELECT id FROM runs WHERE session_id = '$session'")"
  parity_sqlite "SELECT 'runs', status, platform, started_by, environment, heal_mode,
      finished_at IS NOT NULL, git_commit IS NOT NULL FROM runs WHERE id = '$run'"
  parity_sqlite "SELECT 'run_results', position, flow_id, status, stopped_at, error_code
    FROM run_results WHERE run_id = '$run' ORDER BY position"
  parity_sqlite "SELECT 'called_flows', r.flow_id, c.flow_id FROM called_flows c
    JOIN run_results r ON r.id = c.run_result_id WHERE r.run_id = '$run'
    ORDER BY r.position, c.flow_id"
  parity_sqlite "SELECT 'step_results', r.flow_id, s.position, s.path, s.flow_id, s.status,
      s.warnings, s.error_code
    FROM step_results s JOIN run_results r ON r.id = s.run_result_id
    WHERE r.run_id = '$run' ORDER BY r.position, s.position"
  echo
  echo "# index row counts for the run"
  parity_sqlite "SELECT 'runs', count(*) FROM runs WHERE id = '$run'
    UNION ALL SELECT 'run_results', count(*) FROM run_results WHERE run_id = '$run'
    UNION ALL SELECT 'called_flows', count(*) FROM called_flows c
      JOIN run_results r ON r.id = c.run_result_id WHERE r.run_id = '$run'
    UNION ALL SELECT 'step_results', count(*) FROM step_results s
      JOIN run_results r ON r.id = s.run_result_id WHERE r.run_id = '$run'"
}

# Per-flow durations (ms) of run session $1: `flow_id<TAB>status<TAB>duration_ms`.
parity_run_flows() {
  parity_sqlite "SELECT r.flow_id, r.status, r.duration_ms FROM run_results r
    JOIN runs ON runs.id = r.run_id WHERE runs.session_id = '$1' ORDER BY r.position"
}

# min, median and max of the numbers on stdin, tab-separated (median: the lower middle, as the soak
# prints it).
parity_stats() {
  sort -n | awk '{ v[NR] = $1 } END { if (NR) printf "%s\t%s\t%s\n", v[1], v[int((NR + 1) / 2)], v[NR] }'
}

# The golden files, `category<TAB>path<TAB>sha256` with a header, tracked files only (a local
# env file or a run's leftovers never count):
#   flow      the fixture's flow files            config   crampet.yaml and .crampet/.gitignore
#   session   recorded events.ndjson sessions      evidence the sessions' frames and artifacts
#   prompt    the agents' prompts and JSON schemas  contract contracts/ (the driver's, once there)
parity_golden() {
  printf 'category\tpath\tsha256\n'
  (cd "$parity_root" && git ls-files -- fixtures packages/ui/Fixtures \
    packages/core/Sources/Agents/Prompts contracts) |
    while read -r path; do
      local category=""
      case "$path" in
        contracts/baseline/*) continue ;;
        contracts/*) category=contract ;;
        fixtures/*.flow.yaml) category=flow ;;
        fixtures/*/.crampet/crampet.yaml | fixtures/*/.crampet/.gitignore) category=config ;;
        packages/ui/Fixtures/*/events.ndjson) category=session ;;
        packages/ui/Fixtures/*) category=evidence ;;
        packages/core/Sources/Agents/Prompts/*) category=prompt ;;
        *) continue ;;
      esac
      printf '%s\t%s\t%s\n' "$category" "$path" "$(shasum -a 256 "$parity_root/$path" | cut -d' ' -f1)"
    done | LC_ALL=C sort -t$'\t' -k1,1 -k2,2
}

# The simulator's name, as a run records it (`deviceName`), from its udid.
parity_device_name() {
  xcrun simctl list -j devices | jq -r --arg id "$1" '.devices[][] | select(.udid == $id) | .name'
}

# The run path: `soak-fixture.sh --cli` with $2 runs on simulator $3, then the sessions they
# wrote, read from the machine store. Work files go in $4; the baseline-shaped results in $5:
#   soak.tsv     run, exit code, wall seconds (as the soak prints them), every run
#   summary.tsv  runs, passed, how many passed runs wrote the first one's shape, and the passed
#                runs' wall min/median/max
#   flows.tsv    per flow, over the passed runs: min/median/max duration in ms (from the index)
#   shape.txt    the first passed run's shape (parity_run_shape)
#   report.txt   the last passed run's output, normalised
parity_capture_run() {
  local cli="$1" runs="$2" device="$3" work="$4" out="$5" name session
  mkdir -p "$work" "$out"
  name="$(parity_device_name "$device")"
  [[ -n "$name" ]] || { echo "error: no simulator $device" >&2; return 2; }
  printf '%s' "$name" >"$work/device"
  parity_sessions >"$work/before"
  "$parity_root/scripts/soak-fixture.sh" --cli "$cli" --runs "$runs" --device-id "$device" \
    --out "$work/soak"
  parity_sessions >"$work/after"
  # This simulator's run sessions, oldest first: another session may be running the fixture
  # elsewhere on the machine at the same time.
  comm -13 "$work/before" "$work/after" | while read -r session; do
    local events="$parity_store/projects/$parity_project_id/sessions/$session/events.ndjson"
    jq -e --arg name "$name" 'select(.event.runStarted.setup.deviceName == $name)' "$events" \
      >/dev/null 2>&1 && printf '%s\t%s\n' "$(head -1 "$events" | jq -r .at)" "$session"
  done | sort | cut -f2 >"$work/sessions"
  if (($(wc -l <"$work/sessions") != runs)); then
    echo "error: found $(wc -l <"$work/sessions" | tr -d ' ') run sessions on $name, not $runs" >&2
    return 2
  fi
  parity_analyse_run "$runs" "$work" "$out"
}

# The second half of parity_capture_run: reads the sessions listed in $2/sessions and the soak's
# outputs in $2/soak into the results in $3.
parity_analyse_run() {
  local runs="$1" work="$2" out="$3" session code
  mkdir -p "$out"
  cp "$work/soak/runs.tsv" "$out/soak.tsv"
  : >"$work/flows"
  # Shapes, the report and times come from the runs that passed: a run the simulator broke (a
  # `simctl launch` timeout, XCTest losing the app) stops early and writes less.
  local first="" last=0 same=0 i=0
  while read -r session; do
    i=$((i + 1))
    code="$(awk -F'\t' -v i="$i" '$1 == i { print $2 }' "$out/soak.tsv")"
    parity_run_shape "$session" >"$work/shape-$i.txt"
    [[ "$code" == 0 ]] || continue
    last=$i
    [[ -n "$first" ]] || first="$work/shape-$i.txt"
    cmp -s "$first" "$work/shape-$i.txt" && same=$((same + 1))
    parity_run_flows "$session" >>"$work/flows"
  done <"$work/sessions"
  if ((last == 0)); then
    echo "error: no run passed; see $work/soak" >&2
    return 2
  fi
  cp "$first" "$out/shape.txt"
  PARITY_TMP="$work" PARITY_DEVICE="$(cat "$work/device")" \
    parity_normalise <"$work/soak/run-$last.log" >"$out/report.txt"

  local wall passed
  wall="$(awk -F'\t' '$2 == 0 { print $3 }' "$out/soak.tsv" | parity_stats)"
  passed="$(awk -F'\t' '$2 == 0' "$out/soak.tsv" | wc -l | tr -d ' ')"
  {
    printf 'runs\t%s\n' "$runs"
    printf 'passed\t%s\n' "$passed"
    printf 'same_shape\t%s\n' "$same"
    printf 'wall_s_min\t%s\nwall_s_median\t%s\nwall_s_max\t%s\n' $wall
  } >"$out/summary.tsv"
  {
    printf 'flow\truns\tmin_ms\tmedian_ms\tmax_ms\n'
    local flow
    for flow in $(cut -f1 "$work/flows" | sort -u); do
      printf '%s\t%s\t%s\n' "$flow" \
        "$(awk -F'\t' -v f="$flow" '$1 == f' "$work/flows" | wc -l | tr -d ' ')" \
        "$(awk -F'\t' -v f="$flow" '$1 == f { print $3 }' "$work/flows" | parity_stats)"
    done
  } >"$out/flows.tsv"
}
