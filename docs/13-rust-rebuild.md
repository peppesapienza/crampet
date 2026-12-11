# 13 — The Rust rebuild

> **Map** (read a section, not the file)
> - §1 goal and scope · §1.1 platforms · §2 what must not change · §3 layout · §4 crate map · §5 conventions ·
>   §6 the GPUI app · §7 milestones · §8 how parity was checked · §9 risks · §10 open questions

The decisions are [ADR-0018](adr/0018-rust-rebuild-with-gpui.md), D72–D74. The cutover (M8) deleted the Swift host on
2026-12-11; the last commit on `main` with the Swift tree is `2a5b2b6`. This doc keeps what still binds the code, and
what the port was checked against.

## 1. Goal and scope

Everything that runs on the host was rebuilt in Rust with the same behaviour, and the SwiftUI app became a
[GPUI](https://gpui.rs) app. The app, the CLI and the engine run on macOS, Linux and Windows (D73). Android and React
Native join iOS as targets. The product, the architecture (02), the domain (03), the flow format (04), the agent
design (06) and the healing design (07) stayed the same: only the implementation language and the UI framework changed.

What is still Swift has to be: CrampetDriver (XCUITest, ADR-0002), with its own small package for the `/v1` types and
the server, and the iOS fixture, which is the app under test. The Android driver will be Kotlin
([device-layer/android](device-layer/android.md)).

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

These contracts are what lets this build open a project the Swift build made, and what the tests check (§8):

- The flow file ([04](04-flow-format.md)), including the canonical writer's exact output (O4).
- `crampet.yaml` and `.crampet/` (D34–D36, D39–D41), with environments and `.env` files.
- The `crampet.sqlite` index (D37) and its migrations, and run evidence with its file names (D26, D30, D65).
- `events.ndjson` lines and `SessionEvent` payloads (D42, D43, D46), and the session lock (ADR-0016).
- The driver's HTTP API `/v1` ([05](05-device-layer.md)), byte-compatible in both directions. The Android driver
  implements the same API; what Android can't do is a capability flag (D19), not a second API.
- The MCP tool surface, the agent view's text, the prompts and the `claude -p` invocation (06, ADR-0007, ADR-0017).
- The CLI's commands, options, output and exit codes ([08](08-interfaces.md)).
- The hard boundaries in AGENTS.md.

## 3. Layout

The repo's layout is in [AGENTS.md](../AGENTS.md#repo-layout). The Android pieces (`crates/device-android`,
`drivers/android/`) and the Android and React Native fixtures are added by M10 and M12.

## 4. Crate map

Each Swift module became one crate, so this table also says where something in the old tree went. "All" means macOS,
Linux and Windows, built and tested on each:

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
| `Driver/API` | `crampet-driver-api` | published language | all | serde types for `/v1`; the driver has its own in `drivers/ios` |
| `Driver/Server` | — | | | moved to `drivers/ios` (Swift) |
| `DeviceIOS` | `crampet-device-ios` | adapter | macOS | simctl, Xcode, `XcodeBuildStrategy` |
| — | `crampet-device-android` | adapter | all | M10: adb, emulator, `GradleStrategy` |
| `DriverClient` (in `DeviceIOS`) | `crampet-driver-client` | adapter | all | the `/v1` client shared by both platforms (#169) |
| `Agents` | `crampet-agents` | adapter | all | |
| `AgentTools` | `crampet-agent-tools` | adapter | all | `rmcp` server on `crampet-http` |
| `Persistence` | `crampet-persistence` | adapter | all | `rusqlite` |
| `Secrets` | `crampet-secrets` | adapter | all | |
| `Engine` | `crampet-engine` | application | all (iOS behind `cfg`) | the `Engine` façade; picks each platform's adapters |
| `*TestSupport` | `crampet-<x>-test-support` | dev-only | all | fakes shared across crates' tests |
| `CrampetCLI` | `crampet-cli` (bin `crampet`) | app | all | `clap` |
| the UI package | see §6 | app | all | |

`crates/architecture` enforces the allowed edges: its test reads `cargo metadata` and checks the crate graph against
the tables in `crates/architecture/src/lib.rs`. A new crate fails it until it's classified there. CI runs the tests on
all three OSes.

## 5. Conventions, Swift → Rust

The Rust conventions are in [AGENTS.md](../AGENTS.md#conventions): they're the Swift ones in Rust's terms. A few that
code comments cite from here:

- Cancellation is a dropped future or a `CancellationToken`, never an error.
- Ports that are held as `Arc<dyn Trait>` are `async_trait` traits.
- One simulator runs one XCUITest session at a time, so the simulator tests are a nextest group with one thread
  (`.config/nextest.toml`).
- A type that holds a secret has a hand-written `Debug` that redacts it, and no `Display`.

## 6. The GPUI app

The UI package's split carried over as crates, so the reducers and the design system test without a window:

| Crate | What it holds |
|---|---|
| `workspace` | models, pure reducers, routes, service traits. **No GPUI dependency**: reducers over `SessionEvent`s, tested over `fixtures/recordings/sessions/` (D61) |
| `design-system` | tokens, styles, domain-free components on GPUI |
| `agent-feed` | the agent feed's components |
| `features` | the screens |
| `app` | composition root: builds the `Engine`, opens windows, menus, the ⌘K palette |

The app runs on macOS, Linux (Wayland and X11) and Windows, like Zed. What needed its own design:
- **Two executors.** GPUI runs its own foreground and background executors. `Engine` runs on tokio. The app owns a
  tokio runtime on its own threads and bridges `Engine` streams into GPUI entities through channels that are read
  from `cx.spawn`. The spike measures the latency and shows that cancellation goes both ways.
  The [spike](spikes/11-tokio-gpui-bridge.md)'s pattern is `crates/app`'s `bridge.rs`: dropping a call or a stream
  on the UI side stops its work, except a write, which runs to its end.
- **Previews (D61, D67).** GPUI has nothing like Xcode previews. The `gallery` binary opens each screen over the
  recorded sessions, which is where the design is decided (D67). It can be backed by screenshot tests later.
- **Windows and stored state.** `crates/app` opens a window per checkout, Welcome and Settings, each with the
  OS's own title bar. Where a Wayland compositor draws none (GNOME), the app draws its own. The appearance, the open windows and each one's route
  and inspector are kept in `app.json` in the store, so a `CRAMPET_STORE` has its own. GPUI has no menu bar on
  Linux or Windows: the shortcuts and the ⌘K palette (Ctrl K) reach every command there.
- **Quitting:** GPUI's quit hook cancels the running sessions, which are logged as cancelled, waits a bounded time for
  them, then stops the runtime, which kills every process tree still running (D75).
- **The live mirror (D62).** Frames go into a GPUI image without copying, if possible. A recording opens in Quick
  Look or the OS's default app, so the app has no decoder (D81).
- **Chrome and type per OS (D56–D58).** Native toolbars and Dynamic Type aren't available. D56–D58 were written for
  macOS (SF Pro and SF Mono, the Mac's window chrome). Each OS needs its answer: the system font where we can, or a
  bundled typeface on every OS.
- **Packaging, per OS (D82).** `scripts/package.sh` builds `Crampet.app`, a `.deb` and an AppImage, or an MSI;
  [packaging/README.md](../packaging/README.md) has the layouts. They're unsigned until M13, which signs and
  notarises them.

## 7. Phases

The migration was milestones M4–M8 in [10-roadmap](10-roadmap.md): foundations, the run path, authoring, the GPUI app
and the cutover. It moved only what the Swift build had (D74). Android (M10), React Native (M12) and everything new
come after it, in Rust.

## 8. How parity is checked

The Swift build can't run any more, so what it did is kept as files, and the tests compare against them:

- **Golden files.** The flows, `crampet.yaml` files, recorded `events.ndjson` sessions and evidence folders in
  `fixtures/` are inputs to the tests: decode, re-encode, compare bytes. Each crate's `tests/golden/` and
  `tests/fixtures/` hold what the Swift code wrote. Their generators went with it, so these outputs aren't regenerated:
  change one only when the behaviour it records is meant to change.
- **The CLI baseline.** `contracts/baseline/` records the CLI's surface, output and exit codes, the golden files'
  hashes and a soak's expectations. `scripts/parity/compare.sh` compares a build with it, on every CI run
  ([its README](../contracts/baseline/README.md)).
- **The driver contract.** `contracts/driver/` holds a request and a response JSON for each `/v1` command and error.
  The `driver-api` tests and the Swift driver package's tests both decode and re-encode them.
- **The soak.** `scripts/soak-fixture.sh` runs the fixture's flows 20 times on a simulator; it takes the CLI to run as
  a parameter, so two builds can be compared.
- **Across platforms.** The Android fixture will have the iOS fixture's screens and the same flows, with per-platform
  overrides only where the platforms differ. Each override is a sign of a gap in the selector model.

## 9. Risks

| Risk | Mitigation |
|---|---|
| GPUI API churn before 1.0 | Upgrade on purpose, one issue per bump |
| GPUI lacks a widget we need (text editing, tables, accessibility) | our own, or ported from gpui-base (Apache-2.0) onto our pinned GPUI (D76); the gaps are listed in [spike 13](spikes/13-gpui-kit.md) |
| The driver's types and the host's drift | the shared JSON contract (§8), run in both test suites |
| GPUI on Windows and Linux is younger than on macOS | the app opens on all three in CI; gaps become issues |
| Windows: no POSIX signals, path and line-ending differences, `claude` on Windows | the three-OS CI matrix |
| The Android driver is a second driver to build and keep in step | the same `/v1` contract fixtures run in its tests; capability flags (D19) for what it can't do |
| Android emulators in CI (nested virtualisation, KVM) | Linux runners with KVM; one emulator per job, like one simulator per E2E suite |
| Accessibility of a custom-drawn UI | a known gap for custom-drawn toolkits |

## 10. Open questions

R-O1 is decided (D74: migrate first, new features in Rust only), R-O3 and R-O4 too (D76: a Zed pin, our own design system), and R-O2, R-O5–R-O7, R-O9 and R-O12 are confirmed as written (D77), R-O8 is D81 and R-O10 is D82. The rest are owner calls. Each one has a working assumption in bold until it's decided, and a decision moves it to
[11-decisions](11-decisions.md).

| # | Question | Working assumption | Needed by |
|---|---|---|---|
| R-O11 | Android driver: our own Kotlin APK, or Appium's UiAutomator2 server behind an adapter first | **Our own**, as for iOS (ADR-0002), so `/v1` stays one API | M10 |
