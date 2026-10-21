#!/usr/bin/env bash
# Builds only the Linux-safe modules (hard boundary 10), one SwiftPM target each.
set -euo pipefail
source "$(dirname "$0")/linux-modules.sh"
cd "$(dirname "$0")/../packages/core"

# The Swift 6.4 build system sometimes segfaults while probing the compiler (a crash in its
# regex parser, not in our code), so a signal death is retried; real build errors are not.
build() {
  local attempt status=0
  for attempt in 1 2 3; do
    swift build --target "Crampet$1" && return 0 || status=$?
    ((status < 128)) && return "$status"
    echo "swift build crashed (exit $status), attempt $attempt of 3"
  done
  return "$status"
}

for module in "${linux_modules[@]}"; do
  echo "::group::swift build --target Crampet$module"
  build "$module"
  echo "::endgroup::"
done
