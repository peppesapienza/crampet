#!/usr/bin/env bash
# Builds CrampetDriver's products into <output> as installs ship them (D55): the .xctestrun and
# the two Debug-iphonesimulator/ apps it runs, nothing else. Point a package's share/crampet/driver
# (Homebrew, #58) or Contents/Resources/driver (the app, #59) at <output>.
#
#   scripts/build-driver-products.sh [--xcode /Applications/Xcode.app] <output>
#
# Without --xcode it builds with the selected Xcode (xcode-select / DEVELOPER_DIR); the products
# only claim to work with that Xcode, which `crampet doctor` checks. It builds a copy of the
# sources, so the checkout's Package.resolved is never rewritten, and keeps the package clones
# (~550 MB) in ~/Library/Caches/crampet/driver-packages for the next run. Needs no signing
# identity.
set -euo pipefail

usage() {
  echo "usage: $0 [--xcode <Xcode.app>] <output>" >&2
  exit 64
}

output=""
while (($#)); do
  case $1 in
  --xcode)
    (($# >= 2)) || usage
    export DEVELOPER_DIR="${2%/}/Contents/Developer"
    [[ -d $DEVELOPER_DIR ]] || { echo "error: no Xcode at $2" >&2; exit 1; }
    shift 2
    ;;
  -*) usage ;;
  *)
    [[ -z $output ]] || usage
    output=$1
    shift
    ;;
  esac
done
[[ -n $output ]] || usage
if [[ -e $output ]] && [[ -n $(ls -A "$output") ]]; then
  echo "error: $output isn't empty" >&2
  exit 1
fi

repo=$(cd "$(dirname "$0")/.." && pwd)
work=$(mktemp -d "${TMPDIR:-/tmp}/crampet-driver-products.XXXXXX")
trap 'rm -rf "$work"' EXIT

xcodebuild -version | paste -sd ' ' -

# The driver project references the package at ../.., so the copy keeps the repo's shape, with
# every folder the manifest declares a target in.
mkdir -p "$work/src"
(cd "$repo" && rsync -a --relative --exclude xcuserdata --exclude .DS_Store \
  Package.swift Package.resolved Sources Tests drivers/ios "$work/src/")

xcodebuild build-for-testing \
  -project "$work/src/drivers/ios/CrampetDriver.xcodeproj" \
  -scheme CrampetDriver \
  -destination 'generic/platform=iOS Simulator' \
  -derivedDataPath "$work/DerivedData" \
  -clonedSourcePackagesDirPath "$HOME/Library/Caches/crampet/driver-packages" \
  -quiet

products="$work/DerivedData/Build/Products"
xctestruns=("$products"/*.xctestrun)
if ((${#xctestruns[@]} != 1)) || [[ ! -f ${xctestruns[0]} ]]; then
  echo "error: expected one .xctestrun in $products" >&2
  exit 1
fi

# The .o files and modules next to the apps are build leftovers that nothing at run time reads.
mkdir -p "$output/Debug-iphonesimulator"
cp "${xctestruns[0]}" "$output/"
for app in CrampetDriverUITests-Runner.app CrampetDriverHost.app; do
  ditto "$products/Debug-iphonesimulator/$app" "$output/Debug-iphonesimulator/$app"
done
# Keep the owner's write bit: the simulator installs a copy with these modes and then writes into
# it, which fails for a-w folders (measured 2026-10-19). Read-only by ownership or volume is fine.
chmod -R u+w,go-w,a+rX "$output"

info="$output/Debug-iphonesimulator/CrampetDriverUITests-Runner.app/PlugIns/CrampetDriverUITests.xctest/Info.plist"
built=$(/usr/libexec/PlistBuddy -c 'Print :DTXcodeBuild' "$info")
echo "CrampetDriver built with Xcode build $built into $output ($(du -sh "$output" | awk '{print $1}'))"
