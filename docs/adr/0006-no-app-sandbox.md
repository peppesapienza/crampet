# 0006 — Ship the Mac app without App Sandbox
Status: Accepted · Date: 2026-09-26

## Context
The app must spawn `xcodebuild` (app builds and CrampetDriver), `xcrun simctl` and `claude`, and must read/write
arbitrary project folders. Sandboxed children inherit the sandbox; simulator control and Xcode builds
don't work under it.

## Decision
Disable App Sandbox, enable Hardened Runtime, and distribute with Developer ID + notarisation outside the Mac App
Store (GitHub releases, Homebrew cask).

## Consequences
+ Everything works like a developer tool (Xcode, Maestro Studio, Proxyman do the same).
− No Mac App Store distribution. Security posture relies on the engine's own guards.
