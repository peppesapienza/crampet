#!/usr/bin/env bash
# Measures a crampet binary against the Swift baseline in contracts/baseline/ (#291): reruns the
# CLI cases (and, with --e2e, the soak) with it and diffs. See contracts/baseline/README.md.
#
#   scripts/parity/compare.sh --cli target/debug/crampet
#   scripts/parity/compare.sh --cli <crampet> --e2e --device-id <udid> [--runs 20]   # macOS only
#   scripts/parity/compare.sh --cli <crampet> --out <dir>    # keep the outputs (default .build/parity/compare)
#
# Exits 0 when nothing differs, 1 on a difference, 2 when it couldn't compare. The comparison is
# crates/parity (`crampet-parity`), so it runs on Windows too; this builds and runs it.
set -uo pipefail

root="$(git rev-parse --show-toplevel)"
log="$root/.build/parity/build.log"
mkdir -p "$(dirname "$log")"
# Cargo's own warnings stay in the log unless the build fails.
cargo build --locked --manifest-path "$root/Cargo.toml" -p crampet-parity >"$log" 2>&1 || {
  cat "$log" >&2
  echo "error: crampet-parity didn't build" >&2
  exit 2
}
# Without --e2e the candidate gets a scratch store, so it can't read or change this machine's (the
# Swift build's sessions and index); the Swift CLI ignores the variable. The soak keeps the shared
# store unless CRAMPET_STORE is set, since the Swift build can only write there.
if [[ " $* " != *" --e2e "* ]]; then
  export CRAMPET_STORE="${CRAMPET_STORE:-$root/.build/parity/store}"
fi
exec "${CARGO_TARGET_DIR:-$root/target}/debug/crampet-parity" "$@"
