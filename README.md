# Crampet

Describe a user journey in plain English. Crampet explores your iOS app on a simulator, records a flow you approve,
and turns it into a deterministic e2e test. When a test breaks, it works out why and proposes a verified fix.

> Status: early development. Deterministic runs work end to end: `crampet run` builds the app, boots a simulator and
> runs flows without any AI. Agent-driven authoring works; self-healing is still being built. See [docs/](docs/README.md)
> for the architecture and the [project board](https://github.com/users/peppesapienza/projects/3) for what comes next.

- A desktop app + the `crampet` CLI, written in Rust, for macOS, Linux and Windows (iOS targets need a Mac)
- Own XCUITest-based driver for the iOS Simulator (Android planned)
- Agents run on Claude Code (your API key or your own Claude login); deterministic runs need no AI
- MIT licensed

## Repository layout

| Path | What |
|---|---|
| `crates/` | The Cargo workspace: one crate per bounded context, the CLI and the app |
| `drivers/ios/` | CrampetDriver: XCUITest runner that controls the iOS Simulator (Swift) |
| `fixtures/sample-ios-app/` | SwiftUI fixture app for driver spikes, contract tests and evals |
| `contracts/` | The driver API's wire format and the behaviour a build is compared with |
| `Crampet.xcworkspace` | The driver and the fixture app in one Xcode window |
| `docs/` | Design docs and ADRs |
| `AGENTS.md` | Guide for contributors and coding agents (build commands, conventions) |

## Build

```bash
cargo run -p crampet-cli --bin crampet -- --help
cargo run -p crampet-app
scripts/check.sh --list   # the checks your change needs before pushing
```

Needs [rustup](https://rustup.rs) (the toolchain is pinned in `rust-toolchain.toml`). Running iOS apps needs Xcode 27
on macOS 27.

See [CONTRIBUTING.md](CONTRIBUTING.md) to contribute.
