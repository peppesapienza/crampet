#!/usr/bin/env bash
# Runs the checks a change needs before it's pushed (AGENTS.md, Commands), picked from the paths it
# touches since <base>, so every session's "checks pass" means the same set. Runs them all, then
# prints a summary; logs go to .build/checks/<check>.log.
#
#   scripts/check.sh                 # changes since origin/main, committed or not
#   scripts/check.sh --base <ref>    # since another base
#   scripts/check.sh --all           # every check, whatever changed
#   scripts/check.sh --fix           # `swift format -i` and `cargo fmt` first
#   scripts/check.sh --e2e           # also the simulator suites (set CRAMPET_E2E_DEVICE_ID to your own)
#   scripts/check.sh --parity        # also the Rust CLI against contracts/baseline (scripts/parity)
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

# The paths swift format covers (AGENTS.md, Commands).
format_paths=(packages/core/Package.swift packages/core/Sources packages/core/Tests
  packages/ui/Package.swift packages/ui/Sources packages/ui/Tests apps/cli/Package.swift
  apps/cli/Sources apps/cli/Tests apps/macos/CrampetMac drivers/ios fixtures/sample-ios-app)

# Committed changes since the merge base, plus staged, unstaged and untracked ones.
changed="$( {
  git diff --name-only "$(git merge-base "$base" HEAD)" HEAD
  git diff --name-only HEAD
  git ls-files --others --exclude-standard
} | sort -u)"

touches() { $all || grep -qE "$1" <<<"$changed"; }

source scripts/linux-modules.sh
linux_pattern="^packages/core/(Package\.swift|Sources/($(IFS='|'; echo "${linux_modules[*]}"))/)"

# Core feeds every other package, so a core change runs their tests and the app build too.
checks=()
touches '\.swift$' && checks+=(format)
touches '^packages/core/' && checks+=(core)
touches "$linux_pattern" && checks+=(linux-imports)
touches '^packages/(core|ui)/' && checks+=(ui)
touches '^(packages/core|apps/cli)/' && checks+=(cli)
touches '^(packages/(core|ui)|apps/macos)/' && checks+=(app)
touches '^(drivers/ios|packages/core/Sources/Driver)/' && checks+=(driver)
touches '^fixtures/sample-ios-app/' && checks+=(fixture)
# The Rust workspace (docs/13-rust-rebuild.md): its crates, and the golden files and contracts its
# tests read. nextest also runs crampet-architecture's dependency-rule test.
rust_pattern='^(Cargo\.(toml|lock)|rust-toolchain\.toml|rustfmt\.toml|clippy\.toml|crates/|contracts/|fixtures/|packages/ui/Fixtures/)'
touches "$rust_pattern" && checks+=(rust-fmt rust-clippy rust-test)
# The Swift side of the driver's /v1 contract reads the same files as crampet-driver-api (a core
# change runs it with the rest of core's tests).
touches '^contracts/driver/' && ! touches '^packages/core/' && checks+=(driver-contract)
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
  echo "▸ swift format -i"
  swift format -i -r "${format_paths[@]}"
  echo "▸ cargo fmt"
  cargo fmt --all
fi

xcodebuild_flags=(-quiet CODE_SIGNING_ALLOWED=NO)

run_check() {
  case "$1" in
    format) swift format lint -r --strict "${format_paths[@]}" ;;
    core) swift test --package-path packages/core ;;
    linux-imports) scripts/check-linux-imports.sh ;;
    ui) swift test --package-path packages/ui ;;
    cli) swift test --package-path apps/cli ;;
    app)
      xcodebuild -project apps/macos/CrampetMac.xcodeproj -scheme CrampetMac \
        -destination 'platform=macOS' "${xcodebuild_flags[@]}" build
      ;;
    driver)
      xcodebuild -project drivers/ios/CrampetDriver.xcodeproj -scheme CrampetDriver \
        -destination 'generic/platform=iOS Simulator' "${xcodebuild_flags[@]}" build-for-testing
      ;;
    fixture)
      xcodebuild -project fixtures/sample-ios-app/SampleApp.xcodeproj -scheme SampleApp \
        -destination 'generic/platform=iOS Simulator' "${xcodebuild_flags[@]}" build
      ;;
    rust-fmt) cargo fmt --all --check ;;
    rust-clippy) cargo clippy --workspace --all-targets --locked -- -D warnings ;;
    rust-test) cargo nextest run --workspace --locked --no-tests=pass ;;
    driver-contract) swift test --package-path packages/core --filter DriverContractTests ;;
    e2e) CRAMPET_E2E=1 swift test --package-path packages/core ;;
    parity) run_parity ;;
    commits) scripts/check-commit-range.sh "$base" ;;
  esac
}

# The Rust CLI (crampet-cli's `crampet`) against the Swift baseline, once it exists; with --e2e,
# the soak too, on $CRAMPET_E2E_DEVICE_ID. contracts/baseline/README.md says what's compared.
run_parity() {
  if [[ ! -f crates/cli/Cargo.toml ]]; then
    echo "no Rust CLI yet (crates/cli): nothing to compare with contracts/baseline"
    return 77
  fi
  cargo build --locked -p crampet-cli --bin crampet || return
  local args=(--cli "$root/target/debug/crampet")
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
  # 77 (automake's "skipped"): the check has nothing to run yet.
  if ((code == 77)); then
    results+=("skip  $check: $(tail -n 1 "$logs/$check.log")")
  elif ((code == 0)); then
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
