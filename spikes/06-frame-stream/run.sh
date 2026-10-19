#!/usr/bin/env bash
# Spike #134: how fast CrampetDriver can stream frames, and what that costs snapshot and act.
#
#   spikes/06-frame-stream/run.sh                    # phases A–E, on its own simulator (created on first use)
#   SPIKE_PHASES=FG spikes/06-frame-stream/run.sh    # the soak: flows 20× with a stream, then a 30-minute stream
#   spikes/06-frame-stream/run.sh --device-name "iPhone 17"
#
# The spike's driver route isn't in main: run.sh applies driver-route.patch for the run and takes it out after.
# Report: .build/spike-06/report.md · frames: .build/spike-06/frames/ · driver log: .build/spike-06/driver.log
set -euo pipefail
here="$(cd "$(dirname "$0")" && pwd)"
repo="$(cd "$here/../.." && pwd)"
patch="$here/driver-route.patch"
if git -C "$repo" apply --check "$patch" 2>/dev/null; then
  git -C "$repo" apply "$patch"
  trap 'git -C "$repo" apply -R "$patch"' EXIT
fi
name="Crampet frame-stream spike"
if ! xcrun simctl list devices available | grep -q "$name"; then
  xcrun simctl create "$name" "iPhone 17" >/dev/null
fi
swift run --package-path "$here" -c release frame-stream-spike "$@"
