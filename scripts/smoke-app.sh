#!/usr/bin/env bash
# Opens the real desktop app on a display, takes a screenshot of Welcome, of the fixture's project
# window and of a recorded session replayed, and checks that the app exits 0 (#320; the app's side
# is crates/app/src/smoke.rs).
#
#   scripts/smoke-app.sh <crampet-app binary> <output folder>
#
# On macOS and Windows it uses the session's screen. On Linux it needs DISPLAY (with ImageMagick's
# `import`) or WAYLAND_DISPLAY (with `grim`, or `weston-screenshooter` when SMOKE_SHOOTER=weston).
set -euo pipefail

app=$1
out=$2
root=$(cd "$(dirname "$0")/.." && pwd)
mkdir -p "$out"
out=$(cd "$out" && pwd)
store=$(mktemp -d)

# The app is a native program: on Windows it needs Windows paths, not Git Bash's.
native() {
  if command -v cygpath >/dev/null; then cygpath -w "$1"; else printf '%s' "$1"; fi
}

screenshot() {
  case "$(uname -s)" in
    Darwin) screencapture -x "$1" ;;
    Linux)
      if [ "${SMOKE_SHOOTER:-}" = weston ]; then
        # It names the file itself and writes it where it runs.
        local taken
        taken=$(mktemp -d)
        (cd "$taken" && weston-screenshooter)
        mv "$taken"/*.png "$1"
      elif [ -n "${WAYLAND_DISPLAY:-}" ]; then
        grim "$1"
      else
        import -window root "$1"
      fi
      ;;
    *)
      SHOT=$(native "$1") powershell -NoProfile -Command '
        Add-Type -AssemblyName System.Windows.Forms, System.Drawing
        $screen = [System.Windows.Forms.SystemInformation]::VirtualScreen
        $image = New-Object System.Drawing.Bitmap($screen.Width, $screen.Height)
        $graphics = [System.Drawing.Graphics]::FromImage($image)
        $graphics.CopyFromScreen($screen.Location, [System.Drawing.Point]::Empty, $screen.Size)
        $image.Save($env:SHOT)'
      ;;
  esac
}

rm -f "$out"/*.ready "$out"/*.shot
CRAMPET_STORE=$(native "$store") \
  CRAMPET_SMOKE=$(native "$out") \
  CRAMPET_SMOKE_PROJECT=$(native "$root/fixtures/sample-ios-app") \
  CRAMPET_SMOKE_SESSION=$(native "$root/packages/ui/Fixtures/sessions/fixture-flows") \
  "$app" >"$out/app.log" 2>&1 &
pid=$!

finish() {
  kill "$pid" 2>/dev/null || true
  echo "--- the app's output"
  cat "$out/app.log"
  rm -rf "$store"
}
trap finish EXIT

for window in welcome project session; do
  waited=0
  until [ -e "$out/$window.ready" ]; do
    if ! kill -0 "$pid" 2>/dev/null; then
      status=0
      wait "$pid" || status=$?
      echo "error: the app exited with status $status before showing the $window window" >&2
      # What a screen shows then may say why.
      screenshot "$out/failure.png" || true
      exit 1
    fi
    if [ "$waited" -ge 180 ]; then
      echo "error: the app never showed the $window window" >&2
      screenshot "$out/failure.png" || true
      exit 1
    fi
    sleep 1
    waited=$((waited + 1))
  done
  # The frame is drawn; give the display's compositor time to show it.
  sleep 3
  screenshot "$out/$window.png"
  echo "took $out/$window.png"
  touch "$out/$window.shot"
done

status=0
wait "$pid" || status=$?
if [ "$status" -ne 0 ]; then
  echo "error: the app exited with status $status" >&2
  exit 1
fi
echo "the app showed its three windows and exited 0"
