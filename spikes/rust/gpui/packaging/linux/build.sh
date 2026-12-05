#!/bin/bash
# Spike #269: builds the .deb and the AppImage with cargo-packager inside Docker (rust:1.100,
# Debian), then installs the .deb in a clean image and runs the app's smoke check there.
# Packages carry stripped binaries: with the spike's line-table debug info the app is 240 MB on
# Linux, 26 MB stripped.
# Usage, from the repo root: spikes/rust/gpui/packaging/linux/build.sh
# The target dir lives on a Docker volume: rustc dies with SIGBUS mmapping files on a macOS bind
# mount (docs/spikes/10-gpui.md).
set -euo pipefail
cd "$(dirname "$0")/../../../../.."
vols=(-v crampet-gpui-cargo:/usr/local/cargo/registry -v crampet-gpui-git:/usr/local/cargo/git
  -v crampet-gpui-rustup:/usr/local/rustup -v crampet-gpui-target:/target
  -v crampet-gpui-tools:/tools)
out=spikes/rust/gpui/target/package/linux
mkdir -p "$out"
docker run --rm "${vols[@]}" -v "$PWD":/repo:ro -v "$PWD/$out":/out -w /work \
  -e DEBIAN_FRONTEND=noninteractive -e APPIMAGE_EXTRACT_AND_RUN=1 \
  -e CARGO_PROFILE_RELEASE_DEBUG=false -e CARGO_PROFILE_RELEASE_STRIP=true rust:1.100 bash -c '
set -euo pipefail
apt-get update -qq
apt-get install -y -qq libxkbcommon-x11-dev libwayland-dev libx11-xcb-dev libxcb1-dev \
  libfontconfig-dev libfreetype-dev libvulkan-dev libssl-dev libzstd-dev clang cmake file \
  squashfs-tools >/dev/null 2>&1
# A writable copy: cargo-packager writes next to the manifest.
cp -r /repo/spikes/rust/gpui /work/gpui && cp /repo/rust-toolchain.toml /work/
ln -s /repo/packages /packages 2>/dev/null || true
cd /work/gpui && rm -rf target && ln -s /target target
[ -x /tools/bin/cargo-packager ] || cargo install --locked --root /tools cargo-packager@0.11.8 -q
export PATH=/tools/bin:$PATH
start=$(date +%s)
cargo build --release --locked -j 4 --bin crampet-app --bin crampet 2>&1 | tail -1
echo "build: $(( $(date +%s) - start )) s"
start=$(date +%s)
cargo packager --release -f deb,appimage 2>&1 | grep -vE "^\s*$" | tail -15
echo "package: $(( $(date +%s) - start )) s"
cp target/package/packager/*.deb target/package/packager/*.AppImage /out/ 2>/dev/null || true
ls -la /out
echo "--- runtime libraries of the app"
ldd target/release/crampet-app | sed "s/ (0x.*//" | sort
'
echo "--- install the .deb in a clean debian:trixie-slim and run the smoke check (no display)"
docker run --rm -v "$PWD/$out":/out:ro -e DEBIAN_FRONTEND=noninteractive debian:trixie-slim bash -c '
set -uo pipefail
apt-get update -qq >/dev/null && apt-get install -y -qq /out/*.deb > /tmp/apt.log 2>&1; tail -2 /tmp/apt.log
dpkg -L crampet | grep -vE "/usr/share/(doc|icons)" ; echo
crampet-app --smoke; echo "exit: $?"
APPIMAGE_EXTRACT_AND_RUN=1 /out/*.AppImage --smoke; echo "appimage exit: $?"
'
