#!/usr/bin/env bash
# Prints the benchmark machine's versions as Markdown, for docs/benchmarks/<date>/environment.md.
set -uo pipefail

root="$(cd "$(dirname "$0")/../.." && pwd)"
target="${CARGO_TARGET_DIR:-$root/target}"
v() { "$@" 2>/dev/null | head -1; }

cat <<EOF
| What | Version |
|---|---|
| Hardware | $(sysctl -n machdep.cpu.brand_string), $(sysctl -n hw.ncpu) cores, $(($(sysctl -n hw.memsize) / 1073741824)) GB |
| macOS | $(sw_vers -productVersion) ($(sw_vers -buildVersion)) |
| Xcode | $(xcodebuild -version | tr '\n' ' ') |
| iOS runtime | $(xcrun simctl list runtimes | grep -E '^iOS' | tail -1) |
| Crampet | $(git -C "$root" rev-parse --short HEAD) ($("$target/release/crampet" --version 2>/dev/null), release build) |
| Maestro | $(MAESTRO_CLI_NO_ANALYTICS=1 v maestro --version) |
| agent-device | $(v agent-device --version) (plugins: $(agent-device plugins list 2>/dev/null | tr '\n' ' ')) |
| Java (Maestro's, Homebrew openjdk) | $(/opt/homebrew/opt/openjdk/bin/java -version 2>&1 | head -1) |
| Node (agent-device's) | $(v node --version) |
| Rust | $(v rustc --version) |
EOF
