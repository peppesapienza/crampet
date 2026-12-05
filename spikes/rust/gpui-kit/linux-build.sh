#!/bin/bash
# Builds the gpui-kit spike on Linux in Docker (rust:1.100, Debian), as spikes/rust/gpui did
# (docs/spikes/10-gpui.md), runs decode_bench there and prints crampet-app's size, stripped.
# Usage, from the repo root: spikes/rust/gpui-kit/linux-build.sh
# The target dir lives on its own Docker volume: rustc dies with SIGBUS mmapping files on a macOS
# bind mount, and 8 jobs ran the 8 GB VM out of memory.
set -euo pipefail
cd "$(dirname "$0")/../../.."
vols=(-v crampet-gpui-cargo:/usr/local/cargo/registry -v crampet-gpui-git:/usr/local/cargo/git
  -v crampet-gpui-rustup:/usr/local/rustup -v crampet-gpuikit-target:/target)
docker run --rm "${vols[@]}" -v "$PWD":/repo:ro -w /work -e DEBIAN_FRONTEND=noninteractive \
  -e CARGO_TARGET_DIR=/target rust:1.100 bash -c '
set -euo pipefail
apt-get update -qq
apt-get install -y -qq libxkbcommon-x11-dev libwayland-dev libx11-xcb-dev libxcb1-dev \
  libfontconfig-dev libfreetype-dev libvulkan-dev libssl-dev libzstd-dev clang cmake >/dev/null 2>&1
cp -r /repo/spikes/rust/gpui-kit /work/gpui-kit && cp /repo/rust-toolchain.toml /work/
rm -rf /work/gpui-kit/target
mkdir -p /packages && ln -s /repo/packages/ui /packages/ui
cd /work/gpui-kit
start=$(date +%s)
cargo build --release --locked -j ${JOBS:-4} --bins 2>&1 | tail -1
echo "build: $(( $(date +%s) - start )) s"
for features in "" components; do
  cargo build --release --locked -j ${JOBS:-4} --bin crampet-app ${features:+--features $features} 2>&1 | tail -1
  cp /target/release/crampet-app /tmp/app && strip /tmp/app
  echo "crampet-app ${features:-base only}: $(stat -c%s /target/release/crampet-app) unstripped, $(stat -c%s /tmp/app) stripped"
done
/target/release/decode_bench | tail -6
'
