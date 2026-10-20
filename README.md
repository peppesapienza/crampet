# Crampet

Describe a user journey in plain English. Crampet explores your iOS app on a simulator, records a flow you approve,
and turns it into a deterministic e2e test. When a test breaks, it works out why and proposes a verified fix.

> Status: early development. The design is done and the monorepo is scaffolded (everything builds); nothing is usable yet. See [docs/](docs/README.md) for the architecture and
> the [project board](https://github.com/users/peppesapienza/projects/3) for what comes next.

- Native macOS app + `crampet` CLI, written in Swift
- Own XCUITest-based driver for the iOS Simulator (Android planned)
- Agents run on Claude Code (your API key or your own Claude login); deterministic runs need no AI
- MIT licensed

## Repository layout

| Path | What |
|---|---|
| `Package.swift`, `Sources/`, `Tests/` | Bounded-context modules (`Sources/Flows` → `CrampetFlows`, …) + `crampet` CLI (SwiftPM) |
| `apps/macos/` | The Crampet macOS app (Xcode project, links the root package) |
| `drivers/ios/` | CrampetDriver: XCUITest runner that controls the iOS Simulator |
| `fixtures/sample-ios-app/` | SwiftUI fixture app for driver spikes, contract tests and evals |
| `docs/` | Design docs and ADRs |
| `AGENTS.md` | Guide for contributors and coding agents (build commands, conventions) |

## Build

```bash
swift build && swift test
xcodebuild -project apps/macos/CrampetApp.xcodeproj -scheme CrampetApp -destination 'platform=macOS' build
```

Requires Xcode 27 on macOS 27.
