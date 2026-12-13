# 0018 — Rebuild Crampet in Rust for macOS, Linux and Windows, with a GPUI app
Status: Accepted (language and UI framework); the crate list and libraries are Proposed until M4's spikes confirm them
Date: 2026-12-05 · Supersedes [ADR-0001](0001-all-swift-core.md) · Amends [0010](0010-ddd-bounded-contexts.md),
[0011](0011-shared-processes-and-http-modules.md), [0013](0013-shared-yaml-module.md),
[0014](0014-macos-ui-package.md), [0015](0015-packages-and-apps-layout.md)

## Context
ADR-0001 put everything in Swift: one SwiftPM package that the SwiftUI app and the CLI link in-process. M1 and most
of M2 and M3 are built that way. The owner has decided to rebuild the whole project in Rust and to build the app
with [GPUI](https://gpui.rs), the GPU-accelerated UI framework from Zed (D72). The rebuild also targets every
desktop platform from the start (D73): the app, the CLI and the engine run on **macOS, Linux and Windows**, so that
teams can test **Android** apps and **React Native** apps from any machine. Android (was M7) and React Native follow the
migration as M10 and M12 (D74).

Some parts can't move to Rust:
- **CrampetDriver** is an XCUITest bundle. XCUITest runs only inside an Xcode UI-test target and its API is
  Objective-C/Swift, so the driver stays Swift (ADR-0002 still holds).
- **The fixture app** (`fixtures/sample-ios-app`) is a SwiftUI app under test. It stays Swift.

The plan, the phases and the open questions are in [13-rust-rebuild](../13-rust-rebuild.md).

## Decision
- **Host side in Rust.** Everything that runs on the host (every bounded context, the adapters, `Engine`, the CLI
  and the app) is rebuilt as a Cargo workspace. The CLI and the app link the `crampet-engine` crate in-process, as
  the CLI and app link `Engine` today. There is still no engine process and no app⇄engine protocol.
- **GPUI for the desktop app**, replacing SwiftUI, on macOS, Linux and Windows. The app is a thin GPUI front-end over `crampet-engine`. The view
  state is still a projection of the event log, and its reducers live in a GPUI-free crate so they test with
  `cargo test` (as D59 and D61 do today).
- **The DDD contexts and the dependency rule carry over as crates** (ADR-0010): one crate per context, named
  `crampet-` + folder (`crates/flows` → `crampet-flows`, imported as `crampet_flows`). The dependency rule
  (`primitives` ← domain ← adapters ← `engine` ← app & CLI) is enforced by the crate graph, as the module graph
  enforces it today.
- **Three host platforms, one codebase.** Every crate builds and is tested on macOS, Linux and Windows. What only
  works on one OS lives in an adapter behind `cfg`: `crampet-device-ios` (simctl, Xcode, the iOS simulator) is
  macOS-only, and `crampet-device-android` (adb, the emulator, Gradle) runs on all three. On Linux and Windows,
  `Engine` has no iOS adapter, and `doctor` and the app say why an iOS target can't run there.
- **React Native through the mobile drivers.** An RN app is an iOS app and an Android app: it runs on the same two
  drivers, and the platform work is in `Projects` (detecting RN and Expo projects, build strategies, Metro).
- **An Android driver of our own**, a Kotlin instrumentation APK (UiAutomator) serving the same `/v1` API through
  `adb forward` ([device-layer/android](../device-layer/android.md)). The host's driver client is shared by both
  platforms.
- **The driver and fixture stay Swift.** The driver's wire types and its HTTP server move out of `packages/core`
  into a small Swift package of the driver's own. The `/v1` API is the contract between the Rust host and the Swift
  driver, and shared JSON fixtures that both sides' tests read keep them in step.
- **The on-disk and wire formats don't change.** The rebuild keeps the flow file (04), `crampet.yaml`, the
  `.crampet/` layout, the `crampet.sqlite` schema, `events.ndjson` (D42, D46), the driver API `/v1` and the MCP tool
  surface. A Swift-built project opens in the Rust build, and every existing fixture (flows, recorded sessions)
  checks the port.
- **Proposed libraries**, which M4's spikes confirm (each needs a line here before it's added, as AGENTS.md's dependency rule
  requires):

  | Need | Swift today | Rust (proposed) |
  |---|---|---|
  | Async runtime | Swift concurrency | `tokio` |
  | Ports as async traits behind `dyn` (`BuildStrategy`, `XcodeProjectReader`, the device ports) | `async` protocol requirements, `any P` | **`async-trait`** (#276, #277): native `async fn` in traits isn't dyn-compatible, and `trait_variant` only adds `Send` bounds; it boxes each call's future, which is noise next to a driver's HTTP round trip |
  | Counting characters as Swift does (grapheme clusters) | `String.count` | **`unicode-segmentation`** (#277): the agent view cuts screen text at 120 characters, a contract (13 §2), and `chars()` counts an emoji or a flag as several |
  | Comparing text as Swift's `==` does (canonical equivalence) | `String ==` | **`unicode-normalization`** (#278): the selector matcher compares labels and texts by `==`, where a precomposed `é` equals `e` + a combining accent; matching NFC forms keeps the fixture selectors' answers (`tests/golden/`) |
  | Searching flows ignoring accents | `localizedStandardContains` | **`unicode-normalization`** (D79, #312), in `crampet-workspace`: both sides case-folded, decomposed (NFD) and stripped of combining marks, so `cafe` finds `Café` |
  | Full case folding, in the same search | `localizedStandardContains` | **`caseless`** 0.2 (D79, #312), in `crampet-workspace`: Unicode's full case folding, so `strasse` finds `Straße` and `file` finds `ﬁle`, which lower-casing doesn't |
  | Child processes | swift-subprocess (`Processes`) | `tokio::process`, plus `rustix` 1.1 (`process`) for process-group signals on Unix (and `termios` for `crampet auth env set --secret`'s unechoed prompt) and `windows-sys` 0.61 for a Job Object on Windows; confirmed on macOS and Linux by [#272](../spikes/08-rust-processes.md) |
  | Loopback HTTP server/client | SwiftNIO (`HTTP`) | `axum` 0.8 on `hyper` 1.x (server; `http1` and `tokio`, no default features), `reqwest` 0.13 (client, no default features: loopback needs no TLS or proxy) |
  | MCP server | official MCP Swift SDK | `rmcp` 3.12 (the official Rust SDK; `server`, `transport-streamable-http-server`, stateless JSON mode), with `tokio-util` for its `CancellationToken`; confirmed with `claude -p` on macOS by [#271](../spikes/09-rust-mcp.md) |
  | YAML, strict read + canonical write | Yams (`YAML`) | **`saphyr-parser`** (confirmed by spike #270, [07-yaml](../spikes/07-yaml.md)): its events, our own composer and strict reader, and our own canonical writer (as in Swift, which doesn't use Yams' emitter) |
  | SQLite | GRDB | `rusqlite` (bundled SQLite); `crampet-parity`, dev tooling, reads the index for the soak comparison on macOS only, without `bundled` (the system SQLite), so it builds for Windows (#291) |
  | JSON | `Codable` | `serde`, `serde_json` |
  | Regular expressions (`matches` text matches, checked when a flow is read) | Swift `Regex` | **`fancy-regex`** 0.21 (D79, #312), in Flows and Execution: pure Rust, on the `regex` engine, plus the lookahead and backreferences that Swift's `Regex` reads. It reads lookbehind too, which Swift 6.4's `Regex` refuses, so Flows refuses it before compiling. `regex` stays in `crampet-parity` |
  | Dates in the local time zone (`Dec 12, 2026 at 1:40 AM`) | `Date.formatted`, `TimeZone.current` | **`jiff`** 1.1 (#317), in `crampet-design-system`: the system's time zone database (bundled on Windows, which has none in the IANA form) and `strftime`, formatted in Foundation's en_US shapes; std has no time zones, and `chrono` needs `chrono-tz` for them |
  | UUIDs (`RunID`, `SessionID`) | Foundation `UUID` | `uuid` (`v4`), printed upper-case and hyphenated as Foundation does |
  | Random bytes (a tool session's bearer token) | `SystemRandomNumberGenerator` | `getrandom` 0.4 (#300): the system's generator, as Swift's, for the token's 32 bytes; `rand` would add a PRNG nothing needs |
  | SHA-256 (the driver cache key, an app's fingerprint, checkout names) | CryptoKit `SHA256` | `sha2` 0.11 (#297): the same digests, so the Rust and Swift builds share the driver cache and DerivedData |
  | Property lists (an app's and the driver's `Info.plist`) | `PropertyListSerialization` | `plist` 1.10, no default features (#297): reads XML and binary plists |
  | CLI parsing | swift-argument-parser | `clap` (builder API, D79: the help and errors are rendered from a static spec to match swift-argument-parser byte for byte) |
  | Errors | `CrampetError` | the same shape `{ code, message, hint? }` as a struct with a closed `Code` enum; `thiserror` only inside adapters; no `anyhow` in libraries |
  | Per-OS paths (config, caches, data) | `~/Library/…` | `directories` (`~/Library/Application Support` on macOS, XDG on Linux, `%APPDATA%` on Windows) |
  | File locks (ADR-0016) | `flock` | `fs4` (`flock` on Unix, `LockFileEx` on Windows) in `crampet-persistence` and `crampet-engine`; `crampet-device-ios` uses std's `File::lock` (#312) |
  | The API key and secret agent variables (ADR-0012, ADR-0017) | Security (`KeychainAPIKeyStore`, `KeychainAgentSecretStore`) | **`keyring`** 3 (#303), in `crampet-agents`: `apple-native` (the same login-Keychain generic passwords the Swift build reads and writes), `windows-native` (Credential Manager) and, on Linux, the Secret Service over D-Bus (D78, #312): `linux-native-async-persistent`, `crypto-rust` and `tokio`, which go through `zbus`, pure Rust, so nothing needs `libdbus` to build. Where no Secret Service answers (headless machines, CI), saving fails with a hint to set the environment variable |
  | UI | SwiftUI | `gpui` and `gpui_platform` 0.3 from crates.io (D76, #328), with the dependency patches its README lists; a git pin of Zed's monorepo until 2026-12-11; no gpui-kit or gpui-component, hard widgets are ours |
  | The code typeface (an asset, not a crate) | SF Mono | **Lilex** 2.601 (OFL 1.1), bundled in `crampet-design-system` beside Lucide's icons (D83, #329): one code face on every OS |
  | Quick Look for evidence files | `.quickLookPreview` | **`objc2`** 0.6 with **`objc2-app-kit`**, **`objc2-foundation`** and **`objc2-quick-look-ui`** 0.3 (#317), in `crampet-app` on macOS only: `QLPreviewPanel`, which GPUI doesn't wrap. GPUI already builds on the first three. Linux and Windows open the file in its default app through GPUI |
  | The app's log file (#333) | stderr | **`tracing`** 0.1 and **`tracing-subscriber`** 0.3 (`fmt` and `std` only), in `crampet-app` (and the `tracing` facade alone in `crampet-device`, for a failure it doesn't pass on, #248; `crampet-engine` also emits warnings through it, #135): events go to a size-capped file in the store (`app.log`, one `app.log.1` backup, 1 MiB each) and to stderr. The CLI keeps stderr |
  | Checking the dependencies (a CI tool, not a crate dependency) | — | **`cargo-deny`** (#330): known vulnerabilities, yanked releases, licences and sources, by `deny.toml` |
  | Packaging (a build tool, not a crate dependency) | the Xcode project | **`cargo-packager`** 0.11.8 (D82, #322) for the `.deb`, the AppImage and the MSI; a script builds the macOS bundle, since cargo-packager can't put the CLI in `Contents/Helpers/` (D55) |

## Alternatives considered
- **Keep all-Swift (ADR-0001).** The owner chose to rebuild.
- **Rust core with a SwiftUI app through FFI (UniFFI or swift-bridge).** This keeps the native SwiftUI chrome but
  adds a generated bridge, two toolchains in the app and async that crosses the FFI boundary. The owner chose GPUI so
  that one language covers the app as well.
- **Another Rust UI crate** (compared 2026-12-05). **iced** (Elm-style, used by System76's COSMIC desktop,
  regular crates.io releases) is the closest alternative, and its update/view model matches our reducers.
  **Slint** has the most stable API (1.x) but its own markup language and a GPL/royalty-free/commercial licence that
  sits awkwardly with open-core (ADR-0009). **egui** is immediate mode and suits tools more than a polished app.
  GPUI was chosen for being proven on Zed, which ships on all three platforms and is a dense, keyboard-first app
  like Crampet. The owner confirmed GPUI after this comparison (2026-12-05).
- **Tauri or another web-view UI.** Rejected for the same reason ADR-0001 rejected Electron and Tauri: a webview
  isn't the native-feeling, GPU-drawn app Crampet wants, and it brings a second language.
- **Port the driver to Rust.** This isn't possible: XCUITest has to run in an Xcode UI-test bundle.
- **Generate the Swift driver types from the Rust ones.** Codegen would be a second build step for a small, stable
  API. Shared JSON fixtures catch drift as well with less machinery. We can revisit this if the API grows.

## Consequences
+ Android and React Native teams on Linux and Windows can use Crampet, and Android CI runs on cheap Linux runners.
  Rust gates the iOS adapter with `cfg(target_os = "macos")`, which is what #170 tried to do in Swift.
+ The crate graph enforces the boundaries that review enforces today. Cargo features and `cfg` replace
  `scripts/check-linux-imports.sh`.
+ GPUI draws on the GPU, which suits the live device mirror and long agent feeds.
− Two languages on the host until the cutover. Swift stays for good in the iOS driver and the fixture, and Kotlin
  joins with the Android driver.
− GPUI is pre-1.0 and tracks Zed. Its API moves, and a minor release can
  break. We upgrade on purpose and budget time for it.
− We lose what SwiftUI and AppKit give for free: Xcode previews (D61 and D67 need a replacement, see
  [13 §6](../13-rust-rebuild.md#6-the-gpui-app)), Dynamic Type (D58), native toolbars and `AVPlayer` for the session
  video (D62). Each one needs its own design.
− CI needs a three-OS matrix, plus an Android emulator job. Packaging, signing and updates are three jobs: a
  notarised `.app` (macOS), a signed installer (Windows) and a Linux package.
− Windows has no POSIX signals, so stopping a child process (`RunningProcess.stopEscalating` today) needs a Windows
  path (a Job Object, then `TerminateProcess`). Paths, line endings (the canonical writer always writes LF) and
  file locks need care too.
− The Mac-specific app decisions (D56–D58, Q11, ADR-0006) become one platform's case, and each OS needs its own
  answer.
− No new features until the migration (M4–M8) is done (D74): healing, Android and React Native wait for it.
− The Swift conventions in AGENTS.md (`some`/`any`, `RawRepresentable` structs, actors) need Rust equivalents. They
  are listed in [13 §5](../13-rust-rebuild.md#5-conventions-swift--rust).

## Validation
- M4: the spikes in [13 §7](../13-rust-rebuild.md#7-phases) all pass. In particular, a GPUI window shows the live
  mirror at the driver's frame rate without dropped frames, and every flow in `fixtures/` round-trips through the
  Rust YAML codec byte for byte.
- M5: the M1 exit check repeated on the Rust CLI, with the fixture's flows green 20/20 through `crampet run`.
- M10: an Android fixture's flows green 20/20 through `crampet run` on Linux and on Windows.
- M8: the Swift core, UI, CLI and app are deleted, and nothing outside `drivers/ios` and `fixtures/` is Swift.
- M12: the React Native fixture's flows pass on Android from every host and on iOS from macOS.
