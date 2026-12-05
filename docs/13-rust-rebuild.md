# 13 — The Rust rebuild

> **Map** (read a section, not the file)
> - §1 goal and scope · §1.1 platforms · §2 what must not change · §3 target layout · §4 crate map · §5 conventions, Swift → Rust ·
>   §6 the GPUI app · §7 milestones and exit criteria · §8 how parity is checked · §9 risks · §10 open questions

The decisions are [ADR-0018](adr/0018-rust-rebuild-with-gpui.md), D72–D74. This doc is the plan; the work itself is
tracked in GitHub issues under milestones M4–M8 ([10-roadmap](10-roadmap.md)). When a milestone finishes, record it
in the roadmap and trim this doc to what's still ahead.

## 1. Goal and scope

Rebuild everything that runs on the host in Rust, with the same behaviour, and replace the SwiftUI app with a
[GPUI](https://gpui.rs) app. The app, the CLI and the engine run on macOS, Linux and Windows (D73). Android and
React Native join iOS as targets. The product, the architecture (02), the domain (03), the flow format (04), the agent
design (06) and the healing design (07) stay the same. Only the implementation language and the UI framework
change.

| Part | Today | After the rebuild |
|---|---|---|
| `packages/core` (every context, adapters, `Engine`) | Swift | Rust crates in `crates/` |
| `packages/ui` (design system, agent feed, Workspace, features) | SwiftUI | GPUI crates in `crates/` |
| `apps/cli` (`crampet`) | Swift | Rust binary crate |
| `apps/macos` (`Crampet.app`) | Xcode project | Rust binary crate for all three OSes, packaged per OS (§6) |
| `drivers/ios` (CrampetDriver) | Swift, XCUITest | **Swift** (it has to be, ADR-0002), with its own small Swift package for the `/v1` types and the server |
| `drivers/android` | — | **Kotlin**, a UiAutomator instrumentation APK serving `/v1` ([device-layer/android](device-layer/android.md)) |
| `fixtures/sample-ios-app` | SwiftUI | **SwiftUI** (it's the app under test) |
| `fixtures/sample-android-app`, `fixtures/sample-rn-app` | — | new fixtures: a native Android app with the same screens as the iOS one, and a React Native app |
| `spikes/`, `scripts/` | Swift, shell | Rust spikes in `spikes/rust/`; scripts updated at cutover and made to run on Windows too |

Out of the migration: new features, Android and React Native included; they follow it (D74, §7). A bug or an
unclear decision that the port uncovers becomes an issue of its own. It's fixed in Rust, and in Swift only if the
parity check needs it, not slipped into the port.

### 1.1 Platforms

| Host | iOS apps | Android apps | React Native apps |
|---|---|---|---|
| macOS | ✓ (simulator; devices later) | ✓ (emulator, devices) | ✓ both platforms |
| Linux | — (Apple's simulator and XCUITest need macOS) | ✓ | ✓ Android only |
| Windows | — | ✓ | ✓ Android only |

- What a host can't run, it says, not hides: `doctor`, `init` and the app explain why an iOS target is skipped on
  Linux and Windows, and `crampet run` exits with a clear error for it.
- A flow stays one file for every platform: per-platform selector overrides and `when: { platform }` (04) are
  already in the format. Authoring on Android re-synthesises the same intents.
- React Native needs no device of its own. It's a project kind (RN and Expo detection in `ProjectInspector`), build
  strategies (`GradleStrategy`, `XcodeBuildStrategy`, `ExpoStrategy`) and Metro: starting it, waiting for the bundle
  and telling a red box from an app failure.

## 2. What must not change

These contracts are what lets the Rust build open a Swift-built project, and they're what the port is tested
against (§8):

- The flow file ([04](04-flow-format.md)), including the canonical writer's exact output (O4).
- `crampet.yaml` and `.crampet/` (D34–D36, D39–D41), with environments and `.env` files.
- The `crampet.sqlite` index (D37) and its migrations, and run evidence with its file names (D26, D30, D65).
- `events.ndjson` lines and `SessionEvent` payloads (D42, D43, D46), and the session lock (ADR-0016).
- The driver's HTTP API `/v1` ([05](05-device-layer.md)), byte-compatible in both directions. The Android driver
  implements the same API; what Android can't do is a capability flag (D19), not a second API.
- The MCP tool surface, the agent view's text, the prompts and the `claude -p` invocation (06, ADR-0007, ADR-0017).
- The CLI's commands, options, output and exit codes ([08](08-interfaces.md)).
- The hard boundaries in AGENTS.md. Each one still applies, restated for crates.

## 3. Target layout

The Rust code sits next to the Swift tree until the cutover (M8), when the Swift host code is deleted:

```
Cargo.toml                  the workspace: members, shared dependency versions, lints, profiles
rust-toolchain.toml         the pinned toolchain
rustfmt.toml, clippy.toml
crates/<context>/           one crate per bounded context or adapter, named crampet-<folder>
crates/ui/…                 the GPUI crates (§6)
crates/app/                 the desktop app binary for all three OSes (composition root)
crates/cli/                 the `crampet` binary
contracts/driver/           JSON fixtures for /v1, read by the Rust and the Swift tests (§8)
drivers/ios/                CrampetDriver, with its own Swift package for the /v1 types and the server
drivers/android/            the Kotlin driver (Gradle project)
fixtures/                   the iOS fixture, plus the Android and React Native ones
```

## 4. Crate map

One Swift module becomes one crate. Folder names stay the same, lowercased with hyphens. "All" means macOS, Linux
and Windows, built and tested on each:

| Swift module (folder) | Crate | Kind | Hosts | Notes |
|---|---|---|---|---|
| `Primitives` | `crampet-primitives` | shared | all | ids, `CrampetError`, platform, roles, geometry, `Secret<T>` |
| `YAML` | `crampet-yaml` | shared | all | strict reader plus canonical writer; the only crate that uses the YAML library (ADR-0013) |
| `Processes` | `crampet-processes` | infra | all | `tokio::process`, line-streamed output; escalating stop is SIGTERM → SIGKILL on Unix, a Job Object then `TerminateProcess` on Windows |
| `HTTP` | `crampet-http` | infra | all | the loopback server on `hyper`/`axum` |
| `Flows` | `crampet-flows` | domain | all | |
| `Execution` | `crampet-execution` | domain | all | `SelectorMatcher`, `Runner` |
| `Authoring` | `crampet-authoring` | domain | all | |
| `Healing` | `crampet-healing` | domain | all | |
| `Projects` | `crampet-projects` | domain | all | |
| `Device` | `crampet-device` | domain | all | |
| `Driver/API` | `crampet-driver-api` | published language | all | serde types for `/v1`; the Swift copy lives in `drivers/ios` |
| `Driver/Server` | — | | | moves to `drivers/ios` (Swift) |
| `DeviceIOS` | `crampet-device-ios` | adapter | macOS | simctl, Xcode, `XcodeBuildStrategy` |
| — | `crampet-device-android` | adapter | all | new: adb, emulator, `GradleStrategy` |
| `DriverClient` (in `DeviceIOS`) | `crampet-driver-client` | adapter | all | the `/v1` client shared by both platforms (#169) |
| `Agents` | `crampet-agents` | adapter | all | |
| `AgentTools` | `crampet-agent-tools` | adapter | all | `rmcp` server on `crampet-http` |
| `Persistence` | `crampet-persistence` | adapter | all | `rusqlite` |
| `Secrets` | `crampet-secrets` | adapter | all | |
| `Engine` | `crampet-engine` | application | all (iOS behind `cfg`) | the `Engine` façade; picks each platform's adapters |
| `*TestSupport` | `crampet-<x>-test-support` | dev-only | all | fakes shared across crates' tests |
| `CrampetCLI` | `crampet-cli` (bin `crampet`) | app | all | `clap` |
| UI package | see §6 | app | all | |

Domain crates may depend only on `crampet-primitives` and `crampet-yaml` (`Flows`, `Projects`), plus pure-Rust
utilities that the workspace allows (`serde`, `thiserror`). `crates/architecture` enforces the allowed edges: its test
reads `cargo metadata` and checks the crate graph against the tables in `crates/architecture/src/lib.rs`, replacing
`scripts/check-linux-imports.sh`. A new crate fails it until it's classified there. The CI matrix runs
`cargo test` on all three OSes, which replaces `scripts/build-linux-modules.sh`.

## 5. Conventions, Swift → Rust

The AGENTS.md conventions carry over. Their Rust form:

| Swift convention | Rust form |
|---|---|
| Swift 6 strict concurrency, `Sendable`, actors for state | `Send + Sync` types; stateful services own their state behind a `tokio::sync::Mutex` or run as a task with a channel. No global mutable state |
| `some P` parameter, stored as `any P` for injected deps | `impl Trait` parameters; injected dependencies stored as `Arc<dyn Trait>`. A type is generic only when its callers use the concrete type |
| Ports as protocols owned by the context | traits in the owning crate, `async fn` in traits (with `Send` bounds via `trait_variant` where needed) |
| Growable external sets as `RawRepresentable` structs | newtypes over `String` (`struct ElementType(Cow<'static, str>)`) with associated consts and `#[serde(transparent)]` |
| Closed sets Crampet owns | `enum` |
| Tolerant one-pass decoding of external formats; wire shapes private | private `serde` structs in the decoding module, converted with `TryFrom`; a missing required field drops the item |
| `CrampetError { code, message, hint? }`; `CancellationError` passes through | the same struct; cancellation is dropping a future or a `CancellationToken`, never wrapped into a `CrampetError` |
| Unstructured `Task {}` needs a why-comment | `tokio::spawn` needs the same comment; prefer `JoinSet` and scoped tasks |
| Secret-holding types hide the secret from `description`, `dump` | hand-written `Debug` (and no `Display`) that redacts; values in `Secret<T>` |
| `let` by default | the default in Rust already; avoid `mut` that isn't needed |
| Methods and extensions over free helpers | inherent methods, trait impls (`From`, `Display`), extension traits private to the adapter |
| Nested types (`ClaudeCodeCLI.Turn`) | submodules (`claude_code_cli::Turn`); a type's own file is `<owner>/<topic>.rs` |
| Long strings as one `"""` literal with `\` | one string literal with `\` line continuations, or `indoc!` |
| Swift Testing, E2E behind `CRAMPET_E2E=1` in a serialized `E2E` suite | `cargo nextest`, with simulator tests marked `#[ignore]` unless `CRAMPET_E2E=1`, and a nextest test group limited to one thread per simulator (`CRAMPET_E2E_DEVICE_ID` unchanged) |
| `swift format`, 2 spaces, 100 columns | `rustfmt` (defaults, `max_width = 100`), `clippy -D warnings`, `cargo deny` |
| Linux-buildable domain modules (boundary 10) | every crate builds on all three OSes; OS-specific code only in adapters, behind `#[cfg(target_os = …)]`, never in domain crates |
| `~/Library/Application Support/Crampet`, POSIX paths | `directories` for per-OS locations; `Path`/`PathBuf`, never string concatenation; files Crampet writes use LF |
| Comments say why, short doc comments | unchanged |
| Conventional commits, issue links | unchanged |

## 6. The GPUI app

The UI package's split carries over as crates, so the reducers and the design system test without a window:

| Today (`packages/ui`) | Crate | Notes |
|---|---|---|
| `Workspace` (models, pure reducers, routes, service traits) | `crampet-workspace` | **No GPUI dependency**: reducers over `SessionEvent`s, tested with `cargo test` over `packages/ui/Fixtures/sessions/` (D61) |
| `DesignSystem` | `crampet-design-system` | tokens, styles, domain-free components on GPUI |
| `AgentFeed` | `crampet-agent-feed` | |
| `Features` | `crampet-features` | the screens |
| `apps/macos` | `crampet-app` (bin) | composition root: builds the `Engine`, opens windows, menus, the ⌘K palette |

The app runs on macOS, Linux (Wayland and X11) and Windows, like Zed. What needs its own design (M4 spikes, then
a decision each):
- **Two executors.** GPUI runs its own foreground and background executors. `Engine` runs on tokio. The app owns a
  tokio runtime on its own threads and bridges `Engine` streams into GPUI entities through channels that are read
  from `cx.spawn`. The spike measures the latency and shows that cancellation goes both ways.
- **Previews (D61, D67).** GPUI has nothing like Xcode previews. The replacement is a `gallery` binary that opens
  each screen over the recorded sessions, which is where the design is decided (D67). It can be backed by
  screenshot tests later.
- **The live mirror and video replay (D62).** Frames go into a GPUI image without copying, if possible. `AVPlayer`
  isn't available, so we decide between decoding the video with AVFoundation through `objc2` and recording frames
  instead of an mp4.
- **Chrome and type per OS (D56–D58).** Native toolbars and Dynamic Type aren't available. D56–D58 were written for
  macOS (SF Pro and SF Mono, the Mac's window chrome). Each OS needs its answer: the system font where we can, or a
  bundled typeface on every OS.
- **Packaging, per OS.** A notarised `Crampet.app` (Info.plist, icon, hardened runtime; ADR-0006 still means no
  sandbox), a signed Windows installer and a Linux package. These replace the Xcode project.
- **Video replay** has the same problem on every OS, which favours one cross-platform answer (a decoder we bundle,
  or recorded frames) over a per-OS player.

## 7. Phases

The migration is milestones M4–M8 in [10-roadmap](10-roadmap.md); each ends with something that runs. It moves
only what the Swift build has (D74). Android (M10), React Native (M12) and everything new come after M8, in Rust.
The Swift tree is frozen and stays the reference until M8.

| Milestone | Scope | Exit |
|---|---|---|
| **M4 Foundations** | Spikes on macOS, Linux and Windows: GPUI with a virtual list and the live mirror at the driver's frame rate, the tokio ⇄ GPUI bridge, packaging, the YAML library (strict read, canonical write), `rmcp` streamable HTTP with `claude -p`, process teardown. Then the workspace, lints, three-OS CI, and `primitives`, `yaml`, `flows`, `projects`, `device`, `execution`, `authoring`, `healing`, `driver-api` | Findings in `docs/spikes/`; ADR-0018's libraries confirmed and the GPUI revision pinned; every flow and `crampet.yaml` in `fixtures/` round-trips byte for byte; the ported tests pass on all three OSes |
| **M5 Run path** | `processes`, `http`, `driver-client`, `device-ios`, `persistence`, `secrets`, `engine` run sessions; CLI `init`, `inspect`, `build`, `run`, `device`, `env`, `doctor` on all three OSes (iOS on macOS) | M1's exit again: the fixture's flows green 20/20 through the Rust `crampet run`, and the Swift app opens the sessions it writes; on Linux and Windows `doctor` explains why iOS needs a Mac |
| **M6 Authoring** | `agents`, `agent-tools`, `engine` authoring; CLI `auth`, `author`; what M2 has built | The authoring run that passes in Swift passes in Rust, at a cost within 20% |
| **M7 GPUI app** | the UI crates and the app on all three OSes, to the screens M3 has (Projects, Flows, Runs with Evidence and the mirror, Agents, Author as far as built); the `gallery` binary | Each screen matches its Swift counterpart over the same recorded sessions; a fixture flow runs from the app on macOS |
| **M8 Cutover** | Delete `packages/`, `apps/cli`, `apps/macos`; the driver's own Swift package; slim `Crampet.xcworkspace` to the driver and the fixture; update CI, scripts, `check.sh`, the skills, AGENTS.md and the docs that name Swift types; set the old ADRs' status | Nothing on the host side is Swift; `scripts/check.sh --all` passes on all three OSes |

The Android and React Native pieces in §1.1, §3 and §4 (`device-android`, `drivers/android`, the new fixtures) land
in M10 and M12. Until then the crates leave room for them: `Engine` picks adapters per platform, and nothing in the
domain crates assumes iOS.

## 8. How parity is checked

- **Golden files.** The flows, `crampet.yaml` files, recorded `events.ndjson` sessions and evidence folders in
  `fixtures/` and `packages/ui/Fixtures/` are inputs to the Rust tests: decode, re-encode, compare bytes.
- **The driver contract.** `contracts/driver/` holds a request and a response JSON for each `/v1` command and error.
  The Rust `crampet-driver-api` tests and the Swift driver package's tests both decode and re-encode them.
- **Ported tests.** Each Swift test target has a Rust counterpart. A test is ported with its cases, not
  reinterpreted. Where the Swift test was wrong, fix it in both trees.
- **Cross-reading.** During M5 to M7, a session written by one build opens in the other (sqlite, event log,
  evidence).
- **The soak.** `scripts/soak-fixture.sh` takes the CLI to run as a parameter, so it compares the two builds on
  the same simulator.
- **Across platforms.** The Android fixture has the iOS fixture's screens and the same flows, with per-platform
  overrides only where the platforms differ. Each override is a sign of a gap in the selector model.

## 9. Risks

| Risk | Mitigation |
|---|---|
| GPUI API churn and lagging crates.io releases | Pin a git revision in the workspace; upgrade on purpose, one issue per bump |
| GPUI lacks a widget we need (text editing, tables, accessibility) | `gpui-component` where it fits; M4's spike lists the gaps before M7 |
| The canonical YAML writer differs by a byte from Yams' output | M4's exit is byte-for-byte round-trips over every fixture; an own emitter if the library's can't be made exact |
| The Swift and Rust driver types drift | the shared JSON contract (§8), run in both test suites |
| Two trees for months | freeze feature work in Swift (R-O1); port context by context in dependency order |
| GPUI on Windows and Linux is younger than on macOS | M4's spikes run on all three, and the gaps they find become issues before M7 |
| Windows: no POSIX signals, path and line-ending differences, `claude` on Windows | the three-OS CI matrix from M4; process teardown and `claude -p` are M4 spikes on Windows |
| The Android driver is a second driver to build and keep in step | the same `/v1` contract fixtures run in its tests; capability flags (D19) for what it can't do |
| Android emulators in CI (nested virtualisation, KVM) | Linux runners with KVM; one emulator per job, like one simulator per E2E suite |
| Accessibility of a custom-drawn UI | GPUI's accessibility support is checked in M4; it's a known gap for custom-drawn toolkits |

## 10. Open questions

R-O1 is decided (D74: migrate first, new features in Rust only). The rest are owner calls. Each one has a working assumption in bold until it's decided, and a decision moves it to
[11-decisions](11-decisions.md).

| # | Question | Working assumption | Needed by |
|---|---|---|---|
| R-O2 | Where the Rust code lives during the rebuild | **Side by side in this repo** (`Cargo.toml`, `crates/`), on `main` | M4 |
| R-O3 | Where GPUI comes from | **A pinned git revision of Zed's standalone GPUI repo**, or the crates.io release if M4 finds it current | M4 |
| R-O4 | Own design system or `gpui-component` | **Own tokens and components (as today), `gpui-component` only for hard widgets** (text input, virtual lists) | M7 |
| R-O5 | `/v1` types in Swift: hand-written plus a contract, or generated | **Hand-written plus the JSON contract** | M4 |
| R-O6 | The replacement for SwiftUI previews | **A `gallery` binary over the recorded sessions** | M7 |
| R-O7 | Indentation | **`rustfmt` defaults (4 spaces), `max_width = 100`** | M4 |
| R-O8 | How the session video is played without `AVPlayer` | **One cross-platform answer, decided after the M4 spike** | M7 |
| R-O9 | Minimum Windows and Linux versions, and the Linux display servers | **Windows 11; Linux with glibc from the last two Ubuntu LTS releases, Wayland and X11** (what GPUI supports) | M5 |
| R-O10 | How the app ships on Linux and Windows | **A signed MSI on Windows; AppImage and `.deb` on Linux**; Homebrew, winget and Flathub later | M7 |
| R-O11 | Android driver: our own Kotlin APK, or Appium's UiAutomator2 server behind an adapter first | **Our own**, as for iOS (ADR-0002), so `/v1` stays one API | M10 |
| R-O12 | Window chrome and typefaces on each OS (D56–D58 were written for macOS) | **The system font and the OS's own window controls on each OS; SF Pro and SF Mono stay on macOS** | M7 |
