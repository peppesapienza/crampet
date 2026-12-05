#!/bin/bash
# Spike #269: builds target/package/macos/Crampet.app from cargo, with a plain script: the app
# binary in Contents/MacOS, the CLI in Contents/Helpers and the driver's products in
# Contents/Resources/driver (D55), an .icns from packaging/icons/icon.png, then signs it with the
# hardened runtime. Ad hoc unless SIGN_IDENTITY names a Developer ID; UNIVERSAL=1 adds x86_64.
# Usage: packaging/macos/build-app.sh   (from spikes/rust/gpui)
set -euo pipefail
cd "$(dirname "$0")/../.."
VERSION=$(grep -m1 '^version' Cargo.toml | cut -d'"' -f2)
BUILD=${BUILD:-1}
MIN_MACOS=${MIN_MACOS:-11.0}
SIGN_IDENTITY=${SIGN_IDENTITY:--}
OUT=target/package/macos
APP=$OUT/Crampet.app

export MACOSX_DEPLOYMENT_TARGET=$MIN_MACOS
# No debug info in the package (a release keeps it aside, in a dSYM).
export CARGO_PROFILE_RELEASE_DEBUG=false CARGO_PROFILE_RELEASE_STRIP=true
targets=(aarch64-apple-darwin)
[[ "${UNIVERSAL:-0}" == 1 ]] && targets+=(x86_64-apple-darwin)
for t in "${targets[@]}"; do
  cargo build --release --target "$t" --bin crampet-app --bin crampet
done

rm -rf "$APP"
mkdir -p "$APP/Contents/MacOS" "$APP/Contents/Helpers" "$APP/Contents/Resources/driver"
for bin in crampet-app:MacOS/Crampet crampet:Helpers/crampet; do
  src=${bin%%:*} dst=${bin#*:}
  lipo -create $(for t in "${targets[@]}"; do echo "target/$t/release/$src"; done) \
    -output "$APP/Contents/$dst"
done
# The release pipeline puts CrampetDriver's built products here (scripts/build-driver-products.sh).
echo "CrampetDriver products go here (D55)." > "$APP/Contents/Resources/driver/README"

sed -e "s/@VERSION@/$VERSION/" -e "s/@BUILD@/$BUILD/" -e "s/@MIN_MACOS@/$MIN_MACOS/" \
  packaging/macos/Info.plist > "$APP/Contents/Info.plist"
plutil -lint "$APP/Contents/Info.plist" >/dev/null

iconset=$(mktemp -d)/AppIcon.iconset
mkdir -p "$iconset"
for s in 16 32 128 256 512; do
  sips -z $s $s packaging/icons/icon.png --out "$iconset/icon_${s}x${s}.png" >/dev/null
  sips -z $((s * 2)) $((s * 2)) packaging/icons/icon.png --out "$iconset/icon_${s}x${s}@2x.png" >/dev/null
done
iconutil -c icns "$iconset" -o "$APP/Contents/Resources/AppIcon.icns"

# Inside out: the helper first, then the bundle (which seals Resources and the main executable).
sign=(codesign --force --timestamp=none --options runtime --sign "$SIGN_IDENTITY")
[[ "$SIGN_IDENTITY" != - ]] && sign=(codesign --force --timestamp --options runtime --sign "$SIGN_IDENTITY")
"${sign[@]}" "$APP/Contents/Helpers/crampet"
"${sign[@]}" --entitlements packaging/macos/Crampet.entitlements "$APP"
codesign --verify --strict --deep "$APP"

ditto -c -k --keepParent "$APP" "$OUT/Crampet.zip"
echo "$APP"
