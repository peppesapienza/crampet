#!/usr/bin/env bash
# Runs the checks a change needs before it's pushed (AGENTS.md, Commands), picked from the paths it
# touches since <base>, so every session's "checks pass" means the same set. Runs them all, then
# prints a summary; logs go to .build/checks/<check>.log.
#
#   scripts/check.sh                 # changes since origin/main, committed or not
#   scripts/check.sh --base <ref>    # since another base
#   scripts/check.sh --all           # every check, whatever changed
#   scripts/check.sh --fix           # `cargo fmt` and `swift format -i` first
#   scripts/check.sh --e2e           # also the simulator suites (set CRAMPET_E2E_DEVICE_ID to your own)
#   scripts/check.sh --parity        # also the CLI against contracts/baseline (scripts/parity)
#   scripts/check.sh --list          # print the checks it would run, run nothing
set -uo pipefail

base=origin/main
all=false
fix=false
e2e=false
parity=false
list=false
while [[ $# -gt 0 ]]; do
  case "$1" in
    --base) base="${2:?--base needs a ref}"; shift 2 ;;
    --all) all=true; shift ;;
    --fix) fix=true; shift ;;
    --e2e) e2e=true; shift ;;
    --parity) parity=true; shift ;;
    --list) list=true; shift ;;
    -h | --help) sed -n '2,12p' "$0" | sed 's/^# \{0,1\}//'; exit 0 ;;
    *) echo "error: unknown option '$1' (see --help)" >&2; exit 2 ;;
  esac
done

root="$(git rev-parse --show-toplevel)"
cd "$root"
logs="$root/.build/checks"
mkdir -p "$logs"
# rustup's cargo, for a shell whose profile doesn't put it on PATH.
command -v cargo >/dev/null || { [[ -f "$HOME/.cargo/env" ]] && source "$HOME/.cargo/env"; }

# What swift format covers: the Swift that's left, the iOS driver and the fixture app.
format_paths=(drivers/ios fixtures/sample-ios-app)

# Committed changes since the merge base, plus staged, unstaged and untracked ones.
changed="$( {
  git diff --name-only "$(git merge-base "$base" HEAD)" HEAD
  git diff --name-only HEAD
  git ls-files --others --exclude-standard
} | sort -u)"

touches() { $all || grep -qE "$1" <<<"$changed"; }

# The Rust workspace: its crates, and the golden files and contracts its tests read. nextest also
# runs crampet-architecture's dependency-rule test.
rust_pattern='^(Cargo\.(toml|lock)|rust-toolchain\.toml|rustfmt\.toml|\.config/|crates/|contracts/|fixtures/)'

checks=()
touches "$rust_pattern" && checks+=(rust-fmt rust-clippy rust-doc rust-test)
touches '^(Cargo\.(toml|lock)|deny\.toml|crates/[^/]+/Cargo\.toml)' && checks+=(rust-deps)
touches '^(\.swift-format$|(drivers/ios|fixtures/sample-ios-app)/.*\.swift$)' && checks+=(format)
touches '^drivers/ios/' && checks+=(driver)
touches '^fixtures/sample-ios-app/' && checks+=(fixture)
# The driver's Swift package, whose contract tests read the same /v1 files as crampet-driver-api.
touches '^(drivers/ios/CrampetDriverCore|contracts/driver)/' && checks+=(driver-contract)
$e2e && checks+=(e2e)
$parity && checks+=(parity)
[[ -n "$(git rev-list --no-merges "$base..HEAD")" ]] && checks+=(commits)

if [[ ${#checks[@]} -eq 0 ]]; then
  echo "Nothing to check: no changes since $base."
  exit 0
fi
if $list; then
  printf '%s\n' "${checks[@]}"
  exit 0
fi

if $fix; then
  echo "▸ cargo fmt"
  cargo fmt --all
  # Only a Mac has the Swift toolchain these need.
  if command -v swift >/dev/null; then
    echo "▸ swift format -i"
    swift format -i -r "${format_paths[@]}"
  fi
fi

xcodebuild_flags=(-quiet CODE_SIGNING_ALLOWED=NO)

run_check() {
  case "$1" in
    format) swift format lint -r --strict "${format_paths[@]}" ;;
    driver)
      xcodebuild -project drivers/ios/CrampetDriver.xcodeproj -scheme CrampetDriver \
        -destination 'generic/platform=iOS Simulator' "${xcodebuild_flags[@]}" build-for-testing
      ;;
    fixture)
      xcodebuild -project fixtures/sample-ios-app/SampleApp.xcodeproj -scheme SampleApp \
        -destination 'generic/platform=iOS Simulator' "${xcodebuild_flags[@]}" build
      ;;
    rust-fmt) cargo fmt --all --check ;;
    rust-clippy)
      cargo clippy --workspace --all-targets --locked -- -D warnings &&
        # Tests may unwrap; what ships says what it expected.
        cargo clippy --workspace --lib --bins --locked -- -D warnings -D clippy::unwrap_used
      ;;
    rust-doc)
      RUSTDOCFLAGS='-D warnings' cargo doc --workspace --no-deps --document-private-items --locked
      ;;
    rust-deps) cargo deny --locked check ;;
    rust-test) cargo nextest run --workspace --locked --no-tests=pass ;;
    driver-contract) swift test --package-path drivers/ios/CrampetDriverCore ;;
    # One test at a time: a simulator runs one XCUITest session.
    e2e) CRAMPET_E2E=1 cargo nextest run --workspace --locked --run-ignored only --test-threads 1 ;;
    parity) run_parity ;;
    commits) scripts/check-commit-range.sh "$base" ;;
  esac
}

# The CLI (crampet-cli's `crampet`) against the baseline; with --e2e, the soak too, on
# $CRAMPET_E2E_DEVICE_ID. contracts/baseline/README.md says what's compared.
run_parity() {
  cargo build --locked -p crampet-cli --bin crampet || return
  local args=(--cli "${CARGO_TARGET_DIR:-$root/target}/debug/crampet")
  if $e2e; then
    args+=(--e2e --device-id "${CRAMPET_E2E_DEVICE_ID:?--parity --e2e needs CRAMPET_E2E_DEVICE_ID}")
  fi
  scripts/parity/compare.sh "${args[@]}"
}

results=()
failed=0
for check in "${checks[@]}"; do
  echo "▸ $check"
  start=$SECONDS
  run_check "$check" >"$logs/$check.log" 2>&1
  code=$?
  if ((code == 0)); then
    results+=("pass  $check ($((SECONDS - start))s)")
  else
    results+=("FAIL  $check ($((SECONDS - start))s)  .build/checks/$check.log")
    failed=1
    tail -n 30 "$logs/$check.log" | sed 's/^/    /'
  fi
done

echo
echo "Checks since $base:"
printf '  %s\n' "${results[@]}"
exit $failed
