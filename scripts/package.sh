#!/usr/bin/env bash
# Builds this OS's packages of the app and the CLI (D82, #322; the layouts are in
# packaging/README.md):
#
#   scripts/package.sh [--driver <folder>]
#
# They land in .build/package/out/, and the debug info stripped from their binaries in
# .build/package/debug-info/. Everything is unsigned (ad hoc on macOS) until M13.
#
# macOS builds CrampetDriver's products for the bundle with scripts/build-driver-products.sh;
# --driver takes ones already built. Linux and Windows need cargo-packager 0.11.8
# (`cargo install --locked cargo-packager@0.11.8`).
set -euo pipefail

usage() {
  echo "usage: $0 [--driver <folder>]" >&2
  exit 64
}

driver=""
while (($#)); do
  case $1 in
  --driver)
    (($# >= 2)) || usage
    driver=$(cd "$2" && pwd)
    shift 2
    ;;
  *) usage ;;
  esac
done

root=$(cd "$(dirname "$0")/.." && pwd)
cd "$root"
version=$(sed -n '/^\[workspace.package\]/,/^$/s/^version = "\(.*\)"/\1/p' Cargo.toml)
package=$root/.build/package
stage=$package/stage
out=$package/out
debug=$package/debug-info
release=${CARGO_TARGET_DIR:-$root/target}/release
rm -rf "$package"
mkdir -p "$stage" "$out" "$debug"

case "$(uname -s)" in
  Darwin)
    os=macos
    # The floor the Swift app had (Q11, D78).
    export MACOSX_DEPLOYMENT_TARGET=27.0
    ;;
  Linux) os=linux ;;
  *)
    os=windows
    # A fresh Windows may lack the C runtime's DLLs.
    export RUSTFLAGS="${RUSTFLAGS:-} -C target-feature=+crt-static"
    ;;
esac

cargo build --release --locked --bin crampet-app --bin crampet

# The licences of the icons, the code font and simslim's lists, which have to come with them.
mkdir "$stage/licenses"
for asset in lilex lucide; do
  cp "crates/design-system/assets/$asset/LICENSE" "$stage/licenses/$asset.txt"
done
cp crates/device-ios/simslim/LICENSE "$stage/licenses/simslim.txt"

# cargo-packager reads its configuration beside the staged files.
packager() {
  sed "s/@VERSION@/$version/" "packaging/$os/packager.toml" >"$package/packager.toml"
  # --verbose: a failing tool's output, WiX's above all, shows only then.
  cargo packager --config "$package/packager.toml" --formats "$1" --verbose
}

macos() {
  if [ -z "$driver" ]; then
    driver=$stage/driver
    scripts/build-driver-products.sh "$driver"
  fi
  local app=$stage/Crampet.app
  mkdir -p "$app/Contents/MacOS" "$app/Contents/Helpers" "$app/Contents/Resources"

  # The two dSYMs can't be Crampet.dSYM and crampet.dSYM: APFS folds case.
  dsymutil "$release/crampet-app" -o "$debug/app.dSYM"
  dsymutil "$release/crampet" -o "$debug/cli.dSYM"
  cp "$release/crampet-app" "$app/Contents/MacOS/Crampet"
  cp "$release/crampet" "$app/Contents/Helpers/crampet"
  strip "$app/Contents/MacOS/Crampet" "$app/Contents/Helpers/crampet"

  ditto "$driver" "$app/Contents/Resources/driver"
  cp -R "$stage/licenses" "$app/Contents/Resources/licenses"
  sed -e "s/@VERSION@/$version/" -e "s/@BUILD@/${BUILD:-1}/" \
    -e "s/@MIN_MACOS@/$MACOSX_DEPLOYMENT_TARGET/" \
    packaging/macos/Info.plist >"$app/Contents/Info.plist"
  plutil -lint "$app/Contents/Info.plist" >/dev/null

  local iconset=$stage/AppIcon.iconset size
  mkdir -p "$iconset"
  for size in 16 32 128 256 512; do
    sips -z $size $size packaging/icons/icon.png --out "$iconset/icon_${size}x$size.png" >/dev/null
    sips -z $((size * 2)) $((size * 2)) packaging/icons/icon.png \
      --out "$iconset/icon_${size}x$size@2x.png" >/dev/null
  done
  iconutil -c icns "$iconset" -o "$app/Contents/Resources/AppIcon.icns"

  # Inside out: the helper first, then the bundle, which seals Resources and the main executable.
  local sign=(codesign --force --timestamp=none --options runtime --sign -)
  "${sign[@]}" "$app/Contents/Helpers/crampet"
  "${sign[@]}" --entitlements packaging/macos/Crampet.entitlements "$app"
  codesign --verify --strict --deep "$app"

  # ditto keeps what a plain zip loses: the bundle's symlinks and permissions.
  ditto -c -k --keepParent "$app" "$out/Crampet-$version-macos-$(uname -m).zip"
}

linux() {
  local bin
  for bin in crampet-app crampet; do
    objcopy --only-keep-debug "$release/$bin" "$debug/$bin.debug"
    objcopy --strip-all --add-gnu-debuglink="$debug/$bin.debug" "$release/$bin" "$stage/$bin"
  done
  if [ -n "$driver" ]; then
    cp -R "$driver" "$stage/driver"
  else
    mkdir "$stage/driver"
    cp packaging/linux/driver-README "$stage/driver/README"
  fi
  appimage_launcher
  packager deb,appimage
}

# cargo-packager 0.11.8 downloads the AppImage's launcher with mode 0744, which appimagetool
# refuses. It keeps one that's already there, so put it there with the right mode first.
appimage_launcher() {
  local tools launcher
  tools=${XDG_CACHE_HOME:-$HOME/.cache}/.cargo-packager/AppImage
  launcher=AppRun-$(uname -m)
  mkdir -p "$tools"
  if [ ! -f "$tools/$launcher" ]; then
    curl -fsSL -o "$tools/$launcher" \
      "https://github.com/tauri-apps/binary-releases/releases/download/apprun-old/$launcher"
  fi
  chmod 755 "$tools/$launcher"
}

windows() {
  # MSVC keeps debug info out of the binary, in a .pdb.
  cp "$release/crampet_app.pdb" "$release/crampet.pdb" "$debug/"
  mkdir "$stage/cli"
  cp "$release/crampet-app.exe" "$stage/Crampet.exe"
  cp "$release/crampet.exe" "$stage/cli/crampet.exe"
  packager wix
}

$os
echo "--- packages"
ls -l "$out"
echo "--- debug info"
du -sh "$debug"/*
