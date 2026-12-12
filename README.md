# Crampet

**Describe a user journey in plain English. Get a deterministic e2e test that fixes itself when your UI drifts.**

Crampet explores your mobile app on a simulator, records a flow you approve, and turns it into a plain, reviewable
test file. Runs don't use AI, so they're fast, cheap and repeatable. When a test breaks, an agent works out why. If
the UI only drifted, it proposes a fix it has already verified, and you accept or reject it.

![The Crampet desktop app: a project's flows, each with its selector grade and last run](docs/assets/readme/project-window.png)

> **Status: early development.** Deterministic runs and agent-driven authoring work end to end on iOS. Self-healing,
> Android and CI packaging come next. See [Progress](#progress) below.

- A desktop app and the `crampet` CLI, written in Rust, for macOS, Linux and Windows (iOS targets need a Mac)
- Our own XCUITest-based driver for the iOS Simulator (Android is planned)
- Agents run on Claude Code with your own Claude login or an API key. Deterministic runs need no AI at all
- MIT licensed

## How it works

```
describe ─▶ agent explores ─▶ you approve ─▶ flow file ─▶ runs, no AI ─▶ on failure: triage ─▶ verified fix ─▶ you accept
```

| Step | What happens | Screenshot |
|---|---|---|
| **1. Author by intent** | Type the journey ("continue past the welcome screen and check the greeting"). A Planner proposes the steps and you review the plan. An Operator walks it on a real simulator through Crampet's device tools, and asks before anything risky. You review the walk, and Crampet writes the flow. | <a href="docs/assets/readme/author-walk-review.png"><img src="docs/assets/readme/author-walk-review.png" width="420" alt="Reviewing an agent's walk before Crampet writes the flow"></a> |
| **2. Run deterministically** | Flows are YAML files in `.crampet/flows/`, committed with your code. `crampet run` builds the app, boots a simulator and runs them with no LLM in the loop. Every run keeps its evidence (snapshots, screenshots, driver logs) and an event log you can replay in the app. | <a href="docs/assets/readme/run-evidence.png"><img src="docs/assets/readme/run-evidence.png" width="420" alt="A run's evidence, by flow"></a> |
| **3. Heal, with proof**<br>*prototype, not built yet* | When a step fails, Crampet sorts the failure into drift, regression, flaky or environment. For drift, a Healer proposes a small patch, checks it against hard rules (it never touches a locked step or an assertion), and reruns it until it passes three times. Nothing changes until you accept it. | <a href="docs/assets/readme/prototype-heal-inbox.png"><img src="docs/assets/readme/prototype-heal-inbox.png" width="420" alt="Prototype of the Heal inbox: a drift proposal with its diff, its guards and three verification runs"></a> |
| **4. Heal in CI**<br>*prototype, not built yet* | In CI, the same pipeline writes the patch and a `heal-summary.md` next to a JUnit report, and never blocks on a person. | <a href="docs/assets/readme/prototype-ci.png"><img src="docs/assets/readme/prototype-ci.png" width="420" alt="Prototype of crampet run in CI, proposing a heal"></a> |

Click a screenshot to see it full size.

## Progress

Each milestone ends with something runnable. The exit criteria are in [docs/10-roadmap.md](docs/10-roadmap.md),
and the work is tracked on the [project board](https://github.com/users/peppesapienza/projects/3).

**Rebuild in Rust (done)**

- [x] **Spikes:** our own XCUITest driver, Claude Code as the agent backend, and MCP over in-process HTTP
- [x] **Foundations:** the Cargo workspace, CI on three OSes and the domain crates
- [x] **Run path:** `crampet run` runs the fixture's flows green 20/20 with no AI
- [x] **Authoring:** `crampet author "<intent>"` turns an intent into a flow that passes under `crampet run`
- [x] **Desktop app (GPUI):** Projects, Flows, Runs with Evidence and the live device mirror, Agents and Author
- [x] **Cutover:** no Swift left on the host. The Swift is now only the driver and the fixture app

**Next**

- [ ] **M9 Authoring and the app, finished:** N verification runs before a flow is golden, the eval harness, the
  Author and Runs screens finished, and session video and replay
- [ ] **M10 Android:** a Kotlin driver serving the same API, from a macOS, Linux or Windows host
- [ ] **M11 Healing:** triage, the Healer, patch invariants, verified proposals and the Heal inbox (only the patch
  invariants are built)
- [ ] **M12 React Native:** RN and Expo apps on both platforms from one flow file
- [ ] **M13 CI and distribution:** `crampet run --ci`, JUnit, heal summaries, a Maestro export, and signed
  installers for three OSes
- [ ] **M14 Code-aware:** the agent proposes source changes, such as accessibility identifiers, and traces
  regressions to a commit

## Try it

```bash
cargo run -p crampet-app                            # the desktop app
cargo run -p crampet-cli --bin crampet -- --help    # the CLI, which does everything the app does
cargo run -p crampet-gallery --bin gallery          # every screen and component, over recorded sessions
scripts/package.sh                                  # this OS's packages (.app, .deb/AppImage or MSI) into .build/package/
```

You need [rustup](https://rustup.rs); `rust-toolchain.toml` pins the toolchain. Running iOS apps needs Xcode 27 on
macOS 27. The sample project is `fixtures/sample-ios-app`. Running its flows needs `.crampet/env/local.env` in that
folder.

## Repository layout

| Path | What |
|---|---|
| `crates/` | The Cargo workspace: one crate per bounded context, plus the CLI and the app |
| `drivers/ios/` | CrampetDriver: the XCUITest runner that controls the iOS Simulator (Swift) |
| `fixtures/sample-ios-app/` | The SwiftUI fixture app for driver spikes, contract tests and evals |
| `contracts/` | The driver API's wire format, and the behaviour a build is compared with |
| `Crampet.xcworkspace` | The driver and the fixture app in one Xcode window |
| `docs/` | Design docs and ADRs |
| `AGENTS.md` | Guide for contributors and coding agents (build commands, conventions) |

Before pushing, `scripts/check.sh --list` shows the checks your change needs. See [CONTRIBUTING.md](CONTRIBUTING.md)
to contribute.
