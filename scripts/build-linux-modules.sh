#!/usr/bin/env bash
# Builds only the Linux-safe modules (hard boundary 10), one SwiftPM target each.
set -euo pipefail
cd "$(dirname "$0")/.."
source scripts/linux-modules.sh

for module in "${linux_modules[@]}"; do
  echo "::group::swift build --target Crampet$module"
  swift build --target "Crampet$module"
  echo "::endgroup::"
done
