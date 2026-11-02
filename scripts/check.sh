#!/usr/bin/env bash
# Runs the checks a change needs before it's pushed (AGENTS.md, Commands), picked from the paths it
# touches since <base>, so every session's "checks pass" means the same set. Runs them all, then
# prints a summary; logs go to .build/checks/<check>.log.
#
#   scripts/check.sh                 # changes since origin/main, committed or not
#   scripts/check.sh --base <ref>    # since another base
#   scripts/check.sh --all           # every check, whatever changed
#   scripts/check.sh --fix           # `swift format -i` first (and Biome, for the prototype)
#   scripts/check.sh --e2e           # also the simulator suites (set CRAMPET_E2E_DEVICE_ID to your own)
#   scripts/check.sh --list          # print the checks it would run, run nothing
set -uo pipefail

base=origin/main
all=false
fix=false
e2e=false
list=false
while [[ $# -gt 0 ]]; do
  case "$1" in
    --base) base="${2:?--base needs a ref}"; shift 2 ;;
    --all) all=true; shift ;;
    --fix) fix=true; shift ;;
    --e2e) e2e=true; shift ;;
    --list) list=true; shift ;;
    -h | --help) sed -n '2,11p' "$0" | sed 's/^# \{0,1\}//'; exit 0 ;;
    *) echo "error: unknown option '$1' (see --help)" >&2; exit 2 ;;
  esac
done

root="$(git rev-parse --show-toplevel)"
cd "$root"
logs="$root/.build/checks"
mkdir -p "$logs"

# The paths swift format covers (AGENTS.md, Commands).
format_paths=(packages/core/Package.swift packages/core/Sources packages/core/Tests
  packages/ui/Package.swift packages/ui/Sources packages/ui/Tests apps/cli/Package.swift
  apps/cli/Sources apps/cli/Tests apps/macos/CrampetMac drivers/ios fixtures/sample-ios-app
  scripts/generate-tokens.swift)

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
touches '^(packages/(core|ui)/|fixtures/sample-ios-app/\.crampet/)' && checks+=(ui)
touches '^(packages/core|apps/cli)/' && checks+=(cli)
# The design tokens' two sides, and the prototype that reads them and the recorded sessions (ADR-0018).
touches '^(packages/ui/Tokens/|scripts/generate-tokens\.swift|packages/ui/Sources/DesignSystem/(Resources/Colors\.xcassets/|Tokens/Tokens\+Generated\.swift)|apps/prototype/src/styles/tokens\.css)' \
  && checks+=(tokens)
touches '^(apps/prototype/|packages/ui/(Tokens/|Fixtures/sessions/projected\.json))' && checks+=(prototype)
touches '^(packages/(core|ui)|apps/macos)/' && checks+=(app)
touches '^(drivers/ios|packages/core/Sources/Driver)/' && checks+=(driver)
touches '^fixtures/sample-ios-app/' && checks+=(fixture)
$e2e && checks+=(e2e)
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
  if [[ " ${checks[*]} " == *" prototype "* ]]; then
    echo "▸ biome check --write (apps/prototype)"
    (cd apps/prototype && pnpm install --frozen-lockfile >/dev/null && pnpm format)
  fi
fi

xcodebuild_flags=(-quiet CODE_SIGNING_ALLOWED=NO)

run_check() {
  case "$1" in
    format) swift format lint -r --strict "${format_paths[@]}" ;;
    core) swift test --package-path packages/core ;;
    linux-imports) scripts/check-linux-imports.sh ;;
    ui) swift test --package-path packages/ui ;;
    cli) swift test --package-path apps/cli ;;
    tokens) swift scripts/generate-tokens.swift --check ;;
    prototype)
      (cd apps/prototype && pnpm install --frozen-lockfile && pnpm lint && pnpm typecheck \
        && pnpm build)
      ;;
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
    e2e) CRAMPET_E2E=1 swift test --package-path packages/core ;;
    commits) scripts/check-commit-range.sh "$base" ;;
  esac
}

results=()
failed=0
for check in "${checks[@]}"; do
  echo "▸ $check"
  start=$SECONDS
  if run_check "$check" >"$logs/$check.log" 2>&1; then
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
