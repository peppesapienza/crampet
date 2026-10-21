#!/usr/bin/env bash
# Fails if a Linux-safe module imports anything but Crampet modules, Foundation, the Swift
# standard-library modules, Yams or SwiftNIO (hard boundary 10). An allow-list, so a guarded
# `#if canImport(AppKit)` import is caught too: an Apple-only import belongs in an adapter.
set -euo pipefail
source "$(dirname "$0")/linux-modules.sh"
cd "$(dirname "$0")/../packages/core"

allowed='^(Crampet[A-Za-z]*|Foundation|Synchronization|Yams|NIO[A-Za-z0-9]*)$'
failed=0

for module in "${linux_modules[@]}"; do
  while IFS=: read -r file line text; do
    # `import Foo`, `@testable import Foo`, `import struct Foo.Bar`, `import Foo.Bar`
    name=$(sed -E 's/^[[:space:]]*(@[A-Za-z_]+[[:space:]]+)*import[[:space:]]+((struct|class|enum|protocol|func|var|let|typealias)[[:space:]]+)?([A-Za-z0-9_]+).*/\4/' <<<"$text")
    if ! [[ $name =~ $allowed ]]; then
      echo "error: $file:$line: '$name' is not allowed in packages/core/Sources/$module (Linux-safe module)"
      failed=1
    fi
  done < <(grep -rnE '^[[:space:]]*(@[A-Za-z_]+[[:space:]]+)*import[[:space:]]' "Sources/$module" --include='*.swift' || true)
done

exit $failed
