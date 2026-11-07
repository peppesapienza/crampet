# Crampet

Describe a user journey in plain English. Crampet explores your iOS app on a simulator, records a flow you approve,
and turns it into a deterministic e2e test. When a test breaks, it works out why and proposes a verified fix.

> Status: early development (milestone M1). Deterministic runs work end to end: `crampet run` builds the app, boots a
> simulator and runs flows without any AI. Agent-driven authoring and self-healing are still being built. See [docs/](docs/README.md) for the architecture and
> the [project board](https://github.com/users/peppesapienza/projects/3) for what comes next.

- Native macOS app + `crampet` CLI, written in Swift
- Own XCUITest-based driver for the iOS Simulator (Android planned)
- Agents run on Claude Code (your API key or your own Claude login); deterministic runs need no AI
- MIT licensed

## Repository layout

| Path | What |
|---|---|
| `packages/core/` | Bounded-context modules (`Sources/Flows` → `CrampetFlows`, …), a SwiftPM package |
| `packages/ui/` | The Mac app's UI: design system, view models, screens (SwiftPM) |
| `apps/macos/` | The Crampet macOS app (`CrampetMac.xcodeproj`, builds `Crampet.app`) |
| `apps/cli/` | The `crampet` CLI (SwiftPM) |
| `Crampet.xcworkspace` | Everything above in one Xcode window |
| `drivers/ios/` | CrampetDriver: XCUITest runner that controls the iOS Simulator |
| `fixtures/sample-ios-app/` | SwiftUI fixture app for driver spikes, contract tests and evals |
| `docs/` | Design docs and ADRs |
| `AGENTS.md` | Guide for contributors and coding agents (build commands, conventions) |

## Build

```bash
swift test --package-path packages/core
scripts/crampet --help
xcodebuild -project apps/macos/CrampetMac.xcodeproj -scheme CrampetMac -destination 'platform=macOS' build
scripts/check.sh --list   # the checks your change needs before pushing
```

Requires Xcode 27 on macOS 27.

See [CONTRIBUTING.md](CONTRIBUTING.md) to contribute.
