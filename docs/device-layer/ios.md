# 05 — Device layer: iOS: simctl and CrampetDriver

Part of [05 — Device layer](../05-device-layer.md); read that first for the context.

## 2. iOS lifecycle via `simctl` (no driver needed)

| Need | Mechanism |
|---|---|
| list/boot/shutdown | `xcrun simctl list -j devicetypes devices` (each device's model), plain `list -j devices` when polling a state, `boot`, `bootstatus -b`, `shutdown` |
| create/delete | `simctl list -j runtimes` (each runtime's supported device types), `simctl create <name> <device type> <runtime>`, `simctl delete <udid>` ([below](#creating-simulators)) |
| install/uninstall | `simctl install`, `simctl uninstall` (clearState = uninstall + install) |
| launch with args/env | `simctl launch --terminate-running-process <udid> <bundleId> args…`, env via `SIMCTL_CHILD_*` |
| deep links | `simctl openurl` |
| permissions | `simctl privacy <udid> grant|revoke|reset <service> <bundleId>`. No camera or notifications service: those prompts are handled in the flow (`UNSUPPORTED` from `setPermission`) |
| appearance / status bar | `simctl ui <udid> appearance`, `simctl status_bar <udid> override …` |
| push, location, erase (planned) | `simctl push`, `simctl location`, `simctl erase` |
| screenshot / video | `simctl io <udid> screenshot`, `simctl io <udid> recordVideo --codec=h264` (ready when it prints "Recording started", ~0.2 s; stopped with SIGINT) |
| logs | `simctl spawn <udid> log show --style ndjson --info --start @<epoch> --predicate 'process == "<CFBundleExecutable>"'` (the executable from `simctl appinfo`; `@<epoch>` because `log show` rejects ISO dates). Lines from `com.apple.*` subsystems are marked `isSystem` |
| crashes | `.ips` files in the host's `~/Library/Logs/DiagnosticReports`, written ~4–6 s after the crash: header line with `bundleID`, body with `coalitionName` `com.apple.CoreSimulator.SimDevice.<udid>`, exception, termination and the faulting thread. Swift's `fatalError` message is **not** in a simulator report; it's in the app log |

`SimctlLifecycle` (`crates/device-ios/src/simulator`) implements `DeviceLifecycle` with these. Every shell-out goes
through the `processes` crate's `ProcessRunner` (ADR-0011).

### Creating simulators
`boot` creates a simulator when no available one matches the spec's model and OS (D66;
`simulator/creating.rs`). It tries the installed iOS runtimes that match the OS, newest first, and the
first whose supported device types include the model wins. The simulator is named `Crampet <model> (iOS <version>)`
(`Crampet iPhone 17 (iOS 27.0)`), so later runs select it like any other and `delete_created` (`crampet doctor
--clean`) finds it by that exact name, whichever project made it. Crampet never downloads a runtime. Both failures are
`DEVICE_NOT_FOUND`:
- no matching runtime is installed: "No iOS 27 simulator runtime is installed", with the hint to install one in
  Xcode › Settings › Components or with `xcodebuild -downloadPlatform iOS -buildVersion 27`;
- none of them runs the model: "Xcode has no "<model>" simulator for iOS 27", with the newest runtime's models
  (`Models: …`).

### Services a simulator goes without
A project can turn off groups of iOS's background services (D84; `SystemService`, `simulator/services.rs`). They start
with every simulator and keep the Mac busy for minutes after a boot.

- **Which simulator.** One `boot` creates as above, named `Crampet <model> (iOS <version>, fewer services)`. A spec with
  services off picks only that one, and a spec without never does. `doctor --clean` deletes it too.
- **How.** The simulator's launchd reads which jobs are off from
  `/private/var/tmp/com.apple.CoreSimulator.SimDevice.<udid>/disabled.plist` as it boots. `boot` writes the project's
  there, keeping launchd's own entries, before it boots the simulator, and shuts it down first when it's booted with
  others. It looks at the simulator once its claim is held, as sessions and projects share it.
- **Not a given.** The file is an undocumented detail of CoreSimulator. Each `boot` asks
  `launchctl print-disabled` what's really off, and that is what the run records (`RunSetup::services_off`), also for this
  simulator picked by its id. A service that stayed on is a warning in Crampet's log, and the run goes on; so it does when
  launchd doesn't answer, recording what was asked for. Below iOS 18.5 simulators forget the file, so every service stays on.
- **Never turned off:** `gamed`, without which each XCUITest launch takes 10 s longer, `assistantd` and `sharingd`
  (simslim's findings).

## 3. CrampetDriver (iOS, our own XCUITest runner)

### What it is
`drivers/ios/CrampetDriver.xcodeproj` contains:
- `CrampetDriverHost`: an empty iOS app that XCTest UI tests need as a host.
- `CrampetDriverUITests`: one long-running test method, `testServe()`. It starts an HTTP/1.1 server
  (SwiftNIO; [ADR-0011](../adr/0011-shared-processes-and-http-modules.md)) on `127.0.0.1:<port>` and serves until told to stop. Only the XCTest-bound
  parts live in the bundle; the server and router come from the `CrampetDriverCore` package and are
  unit-tested on macOS without a simulator. Simulators share the host
  network stack, so the host connects to localhost directly.
- `drivers/ios/CrampetDriverCore` holds the `/v1` types, the router and the HTTP server, and depends on SwiftNIO
  only. The host's types are the `driver-api` crate: `contracts/driver/` keeps the two ends in step.

### Build & launch
In `crates/device-ios/src/driver` (`DriverBuild`, `DriverProcess`):
1. `DriverBuild` gets the driver's `.xctestrun`. In a checkout, or from `CRAMPET_DRIVER_SOURCES`, it runs
   `xcodebuild build-for-testing -project drivers/ios/CrampetDriver.xcodeproj -scheme CrampetDriver
   -destination 'generic/platform=iOS Simulator'` from the sources [found below](#where-the-driver-is), into a
   cache under `~/Library/Application Support/Crampet/driver/` (D55). An install ships the products already built
   (`DriverProducts`) and uses them as they are, with no build (D55 as amended 2026-10-19, #138).
   - Cache entry: `<crampet-version>/<xcode-build>/<hash>/`, where the version is `primitives`' `VERSION` (the
     CLI's `--version` too) and the hash is SHA-256 over everything the build reads from the repo: the project (with
     its `Package.resolved`), `CrampetDriverHost`, `CrampetDriverUITests` and `CrampetDriverCore`'s sources and
     manifest, all under `drivers/ios`, ignoring `xcuserdata` and Markdown (16 hex digits). The app and the
     CLI of one version share a build, two versions never do, and in a checkout, where the version stays put, the
     hash catches a driver change. A new Xcode or any change to those means one rebuild; everything else is a cache
     hit (~0.1 s). Skew that slips through anyway is caught by the protocol version check at connect (step 3).
   - Packages come from the driver project's pins only (`-onlyUsePackageVersionsFromResolvedFile`), the ones the key
     hashed. Without it a build resolved newer versions from the shared clones, rewrote `Package.resolved` and cached
     them under the old key, which a checkout then reused: two fixture flows failed with it and passed with a fresh
     build (#157, 2026-10-20).
   - Only `Build/Products` is kept (an `.xctestrun` references its products relative to itself, ~8 MB), moved into
     place atomically. Package clones are shared by a version's keys in `<crampet-version>/SourcePackages/`, never
     across versions, which may pin other dependency versions and build at the same time.
   - Cold build: 18–23 s measured (2026-09-30, Xcode 27.0), about 20 s warm and about 110 s cold with the package
     clone (2026-10-19). The first build also clones the package's dependencies (SwiftNIO and what it pins).
     That is the dev path: installs ship the built products, so users never wait
     for it (O1, closed by D55). `crampet doctor` builds it the same way.
2. Per device session, `DriverProcess` picks a free loopback port and a random token and runs
   `xcodebuild test-without-building -xctestrun <file> -destination id=<udid>
   -only-testing:CrampetDriverUITests/CrampetDriverUITests/testServe` as a supervised child, with
   `TEST_RUNNER_CRAMPET_DRIVER_PORT` / `TEST_RUNNER_CRAMPET_DRIVER_TOKEN` in its environment. xcodebuild strips the
   `TEST_RUNNER_` prefix and passes the rest to the test runner, so the `.xctestrun` is used as built (no copying or
   editing `TestingEnvironmentVariables`). Its output goes to a log file.
3. Poll `GET /v1/health` (every 250 ms, 2 s per request) until it answers with this host's `protocolVersion`.
   Cold start is 5–12 s (S1 and the E2E test); the default budget is 60 s. An early exit or a timeout fails with
   `DRIVER_START_FAILED` and the log tail.
4. Keep the driver alive across flows in a run. `DriverProcess` watches the child and reports `.exited(code)` if it
   dies; `stop()` sends `/v1/shutdown`, then escalates SIGINT → SIGTERM → SIGKILL. Planned: restarting it on a crash
   or a failed health check, recorded as an `environment` event.

### One session per simulator
XCUITest can't share a simulator: a second driver fails to start and ends the first (2 of 2 tries, 2026-12-16, #371).
So `SimctlLifecycle::boot` takes an exclusive `flock` on `~/Library/Application Support/Crampet/simulators/<udid>.lock`,
in one place whatever `CRAMPET_STORE` says, before it boots, reboots or installs anything.
- The file says who holds it (process, program, whether it's ending), for the message a refused Crampet shows.
- The kernel drops the lock when its process dies, but that process's `xcodebuild` stays up and breaks the next run. So
  whoever gets the lock first stops any `xcodebuild` still running `CrampetDriver`'s test on that simulator: with the
  lock held, it belongs to no one. It's found by its arguments, not by a recorded process id, which could be missing
  or reused.

### Where the driver is
Crampet finds the driver in one of two forms (D55, #14, amended 2026-10-19): **built products** in an install, and
**sources** in a checkout or a `CRAMPET_DRIVER_SOURCES` folder, built on first use. `DriverSources::locate`
finds a folder, and the first candidate that has what it needs wins:

1. `CRAMPET_DRIVER_SOURCES`, for development and CI, with a leading `~` expanded (a quoted or env-file value arrives
   unexpanded). A folder named here that doesn't hold the sources is `CONFIG_INVALID`: it never falls through to
   another candidate.
2. Relative to the running executable, after resolving symlinks:
   `../share/crampet/driver`, then `../Resources/driver`. These hold built products: an `.xctestrun` and the two
   `Debug-iphonesimulator/` apps it runs (`DriverProducts`), used with no build. Sources there are still accepted
   after products, as the fallback, until #145 measures products across Xcode versions; then these take products
   only (D55, 2026-10-20).
3. The checkout `crampet` was compiled in, which is what `cargo run` uses.
4. Otherwise `BUILD_FAILED`, listing where it looked, with a hint to set `CRAMPET_DRIVER_SOURCES`.

A sources folder counts only if it has what the build reads (the requirements are
[below](#a-crampet_driver_sources-folder)). `XcuiTestDriverLauncher` and `doctor` look
with the Engine's environment (D44) and build into the same cache (`<store>/driver`). `crampet doctor` shows the
folder, whether it holds sources or the built driver, and why it was picked ("Driver location"). The
executable, the environment and the checkout are parameters, so the unit tests lay out each install in a temporary
folder.

**The layout contract for installs (M13: the Homebrew formula #58, the app bundle #59).**
- Where: a formula installs `<prefix>/bin/crampet` and `<prefix>/share/crampet/driver/`. The app has
  `Crampet.app/Contents/Resources/driver/` and its own `crampet` in `Contents/Helpers/`, not `Contents/MacOS/`, where
  the app's executable `Crampet` is the same name on a case-insensitive volume (the default). Its "Install
  command-line tool" item symlinks that binary into `PATH`, and a cask can expose the same binary. Symlinks are
  resolved before looking, so `/opt/homebrew/bin/crampet` finds the Cellar's `share/`.
- What: `driver/` holds the built products, as `xcodebuild build-for-testing` leaves them in `Build/Products`: the
  `.xctestrun` and the `Debug-iphonesimulator/` bundles it references (the runner app and the UI-test bundle, ~8 MB),
  with their relative layout unchanged, since an `.xctestrun` names its products relative to itself. No
  `Package.swift`, `Sources/` or package clones.
- Built by the release pipeline, with the Xcode the release supports: `scripts/build-driver-products.sh [--xcode
  <Xcode.app>] <output>` builds from the pinned package versions, like `DriverBuild`, and copies only the `.xctestrun` and the two apps into `<output>` (35 MB; the `.o` files and modules next to them are
  build leftovers). About 7 min cold here (2026-10-19, with the ~550 MB package clone and a loaded Mac); the clones
  are kept in `~/Library/Caches/crampet/driver-packages` for the next run. No signing identity needed.
- The products depend on that Xcode. The UI-test bundle's `Info.plist`
  (`CrampetDriverUITests-Runner.app/PlugIns/CrampetDriverUITests.xctest`) records `DTXcode` and `DTXcodeBuild`, and
  `doctor` compares them with the selected Xcode. Not the runner app's: it keeps those of Apple's XCTRunner template
  (`27A252a` in a `27A266a` build). On a mismatch `doctor` warns, with a hint, and exits 0; it never rebuilds, and runs
  use the products anyway. How far they carry is [below](#built-products-across-xcode-versions).
- Read-only by ownership or by volume, never by mode: a signed app bundle must not change, so the driver is never
  written to in place, and there is no `Package.resolved` to rewrite and no build output. But keep the owner's write
  bit (`u+w`, as the script leaves it): the simulator installs a copy of each app with its modes and then writes into
  that copy, which fails with `copyfile … Permission denied` when the folders are `a-w`. Measured 2026-10-19: the
  products start from a read-only disk image (14 s) and from a writable copy (28 s cold), and fail from an `a-w`
  copy.
- One Crampet version, one set of products: a package must not pair a `crampet` with another release's `driver/`. The
  protocol version check at connect (`/v1`) stays and catches any skew left.

#### Built products across Xcode versions
Not measured yet (#145): on 2026-10-19 only Xcode 27.0 (27A266a) was installed, and the owner chose to ship products
and measure before a release. What one Xcode shows:
- The runner app doesn't embed XCTest. The `.xctestrun`'s `DYLD_FRAMEWORK_PATH` and `DYLD_LIBRARY_PATH` point at
  `__PLATFORMS__/iPhoneSimulator.platform/Developer/…`, so the runner and the UI-test bundle load `XCTest` and
  `libXCTestSwiftSupport` from the Xcode that runs them. Swift comes from the simulator's OS, and only
  `libswiftCompatibilitySpan` ships in the bundle. A product built with Xcode A therefore runs on Xcode B's XCTest:
  whether that works is XCTest's ABI across versions.
- An `.xctestrun` whose `FormatVersion` this Xcode doesn't know fails in 2 s ("Version "99" specified by key
  "FormatVersion" is not a supported value"), which a run reports as `DRIVER_START_FAILED` with the log's tail.
- `MinimumOSVersion` is 18.0 for the bundles (17.0 for the runner template), so a newer simulator runtime is no
  concern; Crampet needs Xcode 27 anyway.

If products break across versions, the fallback is to ship sources too (the lookup accepts them after products), and
that goes back to the owner. If they carry, the install candidates stop accepting sources (D55, 2026-10-20).

#### A `CRAMPET_DRIVER_SOURCES` folder
For driver development and CI, where the driver is built on first use into the cache. Only for those: users of the
CLI and the app never build the driver (D55).
- It is shaped like the repo: `drivers/ios/` (without `xcuserdata`), with `CrampetDriver.xcodeproj`,
  `CrampetDriverHost`, `CrampetDriverUITests` and `CrampetDriverCore`'s `Package.swift` and `Sources`. A checkout is
  the usual case.
- The driver project's `project.xcworkspace/xcshareddata/swiftpm/Package.resolved` pins every package the manifest
  needs. Builds use only those pins and never rewrite the file (#157). A package with no pin is still resolved,
  without being written down, so the cache key doesn't see it: after adding a dependency, update the pins with
  `xcodebuild -resolvePackageDependencies -project drivers/ios/CrampetDriver.xcodeproj` and commit them (seen
  2026-10-21). Its `originHash` differs per checkout path and doesn't need to match.

### The app under test
`XcodeBuildStrategy` (`crates/device-ios/src/build`, the `BuildStrategy` port of `projects`) builds the project's iOS target. Unlike
the driver, it keeps no cache of its own: Xcode's incremental build decides what changed (D47).
- `xcodebuild build -quiet -project|-workspace <root>/… -scheme S -configuration C
  -destination 'generic/platform=iOS Simulator' -derivedDataPath <dd> -skipMacroValidation
  -skipPackagePluginValidation ARCHS=<this Mac's arch> CODE_SIGNING_ALLOWED=NO
  CONFIGURATION_BUILD_DIR=<dd>/Build/Products/<C>-iphonesimulator`.
  - One architecture: a generic destination builds both otherwise, at nearly twice the time. It is the Mac's
    hardware, read at runtime (`hw.optional.arm64`), so an x86_64 Crampet under Rosetta still builds `arm64` for the
    simulator.
  - No signing, which the simulator doesn't need and CI can't provide.
  - No prompt to trust a package's macros and plugins: a CLI build can't answer one.
  - The products folder is passed, so a project that sets its own `CONFIGURATION_BUILD_DIR` or `SYMROOT` still builds
    where Crampet looks for the app. It is the folder Xcode uses by default, so a default project is unaffected.
- `<dd>` is `~/Library/Application Support/Crampet/builds/<projectId>/<checkout>/`. `<checkout>` is a hash of the
  project root's path (resolved, no trailing slash, so every spelling of a folder is one checkout), so two worktrees
  never share Xcode's build database. A `flock` on `<checkout>.lock` serialises builds of one checkout across
  processes (the app and the CLI). `<checkout>.root` holds the root's path and is rewritten by every build, so its time
  is when the checkout was last built.
- **Pruning.** Every build prunes the project's other checkouts, while Xcode builds, whether or not the build
  succeeds. A checkout is removed (DerivedData, copies of the app, any `.discarded-*` beside it, `.lock`, `.root`,
  `.failed.log`) when its recorded root no longer exists (a removed worktree), or when it wasn't built for 30 days
  (`PRUNE_AFTER`), by `.root`'s time, or `.lock`'s for a folder that has a lock but no `.root`. A folder with neither
  has never been built and goes at once: the lock that pruning itself takes to remove it is never read as a build.
  - Never pruned: the checkout just built; one whose lock is held (pruning holds the lock while removing, and a build
    re-takes a lock whose file was removed under it); files that aren't a checkout's (a name of 16 hex digits).
  - The deleting is best effort: a failure leaves the folder for the next build, and a root
    on an unmounted volume counts as gone (the cost of a wrong call is one clean build).
- Measured on the fixture (2026-10-15, Xcode 27.0): about 10 s for a clean build, about 1.2 s for an up-to-date one.
- `force` builds from clean. It moves `<dd>` aside to `<checkout>.discarded-<uuid>`, which is instant, and deletes it
  while Xcode builds. A real DerivedData can take seconds to delete. The next build also deletes any a crash left
  behind.
- Deleting a DerivedData, copying the app and hashing it run on tokio's blocking threads, so they don't stall the
  other tasks.
- **The artifact is a copy** (D48). The `.app` is the one in the products folder with the target's bundle id (if none
  matches, `BUILD_FAILED` naming the apps it did build). Inside the lock, the build clones it (`clonefile`: copy on
  write on APFS, so nearly free; a plain copy elsewhere) into `<checkout>.apps/<uuid>/<App>.app` and returns that as
  `Build.artifact`. The lock is released when `build` returns, and the next build of the checkout, above all a `force`
  one, rewrites or deletes the DerivedData, so a caller installing from it could lose the files; the copy is the
  caller's. Copies are swept when they're a day old (`APPS_KEPT_FOR`), by the next build of the checkout, or with the
  checkout when it's pruned. A caller that keeps one longer copies it.
- A failed build writes its output to `<checkout>.failed.log` and throws `BUILD_FAILED` with that path, like
  `DriverBuild`. No usable Xcode is `TOOLCHAIN_MISSING`. Errors from the file system (the lock's folder, the copy,
  reading the app to hash it) are `CrampetError`s too.
- `Build.fingerprint` is SHA-256 over every file in the copy (16 hex digits), taken after the lock is released, so it
  doesn't hold up other builds. A run records it, so two runs show whether the app under test changed. It covers the
  whole bundle because a Debug build's code is in `<App>.debug.dylib`, not the executable. Every build hashes the
  whole app, a few hundred ms for a large one. That isn't worth a manifest of file sizes and times to skip: it would
  be the cache state D47 rejected, and could go stale.

### API
The platform-neutral HTTP API is specified in [08-interfaces](../08-interfaces.md#1-driver-http-api-v1).

### Snapshot
- `XCUIApplication(bundleIdentifier:).snapshot()` returns an `XCUIElementSnapshot` tree, flattened to
  the driver's `RawSnapshot`, which the host turns into a `Snapshot`
  ([§4](snapshot-normalisation.md#4-snapshot-normalisation--elementnode)).
- `hasFocus` is keyboard focus, read from each snapshot node's `hasKeyboardFocus`: an undocumented attribute the
  snapshot object has (not in `dictionaryRepresentation`), only read (D4). XCTest's own `hasFocus` is the tvOS focus
  engine's and never true for an iOS field. A `hasKeyboardFocus == true` query would find the same field but cost
  10–100 ms per snapshot, where reading the attribute off ~90 nodes takes 0.1 ms (iOS 27, #130).
- One call per snapshot. Never query elements one by one, which is slow.
- Options: `maxDepth`, `interactiveOnly` (applied host-side for the agent view; the raw tree is kept for evidence).
- System surfaces (alerts, permission prompts, keyboard) come from `XCUIApplication(bundleIdentifier: "com.apple.springboard")`
  and are merged into the snapshot with a `surface: .system` flag. An app's own alerts (SwiftUI `.alert`) are not
  system surfaces: they're in the app's tree as an `alert` node, which hides the screen underneath, and each button is
  nested in a button with the same label and identifier (iOS 27; [S1](../spikes/01-driver.md#in-app-alerts-2026-10-05)).
  The snapshot keeps both, because the driver's XCTest queries see both: the host's identity query for the outer one
  carries `index: 0`. The agent view hoists the inner twin (one line, the outer ref), and `SelectorMatcher` must count
  a node nested in a twin (same role, identifier and label) as the same element, so `{ id: "suc.deleteCancel" }`
  matches once (D21). Likewise a static text that only repeats its parent's name (a `NavigationLink` row's title, inside
  its button): the agent view drops it, and `SelectorMatcher` counts it as the parent when a selector matches both
  (`ElementNode.repeatsName(of:)`, shared by the two).

### Input
- Element actions are `POST /v1/act`: resolve the `ElementQuery` via `XCUIElementQuery`, then call the XCUIElement API
  on the result, with the fallback ladder from §1.1. Identifier queries use `matching(identifier:)`, which is the fast
  path; other attributes use an `NSPredicate` on `elementType`/`label`/`title`.
- Text: the driver taps the field (`element.tap()`, the usual XCTest way) until the field itself has keyboard focus
  (`hasKeyboardFocus`, on it or a descendant), tapping again each second, then types into it with `element.typeText()`,
  which XCTest refuses unless that element has focus. It never waits for "a keyboard": the previous field's may still
  be up, and a minimized one never shows (#88). `replace: true` clears first (⌘A + delete, then per-character
  deletes, verifying the field is empty); see [08-interfaces](../08-interfaces.md) for the error codes.
- XCUITest types like a hardware keyboard, so iOS may minimize the software keyboard after typing: it parks below the
  screen and its accessory bar drops to the bottom, then it comes back (within 0.5 s, measured; 0.8–1.2 s on a busy
  Mac). Preparing the device switches `AutomaticMinimizationEnabled` off (`com.apple.keyboard.preferences`; it takes effect at once, #327), so it should not happen; if it does, `hideKeyboard` waits for the keyboard, and fails with `KEYBOARD_NOT_READY` if it stays minimized (D53). `typeText` and
  `clear` wait up to 3 s for it before they return, and leave one that stays minimized as it is: its return moves the
  layout, and a tap landing then lost its target before it lifted, so the app ignored it (#149).
- Before an element action, a target whose centre is under a navigation bar, tab bar or toolbar at the screen's edge
  (one under a third of the screen high: SwiftUI also hosts toolbars in full-screen elements), or off screen, is dragged
  clear in its scroll view (D63). The occlusion check takes a target's content from the tree, not its frame, and counts
  those bars as covering their whole frame: on a tall iPhone a list row scrolled under the floating tab bar got the
  "Pay" tab's tap (#126).
- `XCUICoordinate` is used only for explicit `point` targets, raw `swipe` gestures, the resolved-frame fallback and the
  drag that scrolls a target clear.
- Alerts are handled through SpringBoard buttons, matched by label (host-side policy picks accept/dismiss). With an
  `appId`, the `alert` command also handles the app's own alerts and sheets; it counts only the outermost buttons, so
  a nested SwiftUI button is one button.
- Animations: validated in S1. The app under test opts in with a launch argument (`-crampetDisableAnimations` in the
  fixture) that calls `UIView.setAnimationsEnabled(false)`; that cuts a tap from ~750 ms to ~410 ms. No private XCTest
  API (D4).

### Frames
`POST /v1/screen/frame` serves one JPEG of the screen for the app's live mirror (D62; the command is in
[08-interfaces](../08-interfaces.md#commands)). `FrameCapture` in the driver bundle; spike #134 measured the choices
([06-frame-stream](../spikes/06-frame-stream.md)).
- **Off the main thread** (`capture: offMain`, the default). `XCUIScreen.main.screenshot()` is the public API, but Swift
  marks it main-actor only (`XCUI_SWIFT_MAIN_ACTOR`), so the driver calls the same selectors (`mainScreen`,
  `screenshot`, `PNGRepresentation`) through the Objective-C runtime from a `@concurrent` function, each screenshot
  in an autorelease pool of its own. Decoding, scaling (`UIGraphicsImageRenderer`) and JPEG encoding run off the
  main thread too.
  - Why: XCTest asks testmanagerd for a full-resolution PNG, ~100 ms whatever the output size. On the main actor that
    holds every command up: `snapshot` took ~3× as long, `act` ~100 ms more, and once an `act` stalled for 60 s.
    Off the main thread, `snapshot` and `act` were unchanged and the fixture's flows ran 20/20 green with a stream.
  - It's legal API, but Apple doesn't promise it works off the main thread: recheck it with each new Xcode. When it
    gives no screenshot the command answers `UNSUPPORTED`, hinting at the fallback.
- **The fallback** (`capture: mainActor`): `XCUIScreen.main.screenshot()` on the main actor, at most 2 fps, and only
  while no command runs. `DriverRouter` counts the commands that are running (raw ones excluded, suspended ones
  included), and `whenIdle` runs the capture once there are none, with no suspension point in between, so no
  command starts during it. A command that arrives meanwhile waits for it, up to ~100 ms.
- **The router serves frames off the main actor.** `DriverRouter` is `@MainActor` for the commands, but `respond`
  checks auth and looks raw commands up off it. Routed through the main actor, a frame needs it twice (in and out),
  and each wait is as long as the XCTest call holding it: the stream dropped to 3.1 fps during the flows, against
  6.3 fps served off it.
- **Measured** (#141, 2026-10-19, Xcode 27.0, iPhone 17 simulator, a Mac shared with other agents):
  - The fixture's 6 flows ran green with a host polling `offMain` frames at 0.5× every 140 ms: 742 frames in
    119 s (6.3 fps), 33 KB each, capture p50 111 ms, none failed.
  - The fallback, at 0.33×: 2.2 fps polled back to back while idle, 1.7 fps between back-to-back `act`s, and no
    frame captured during an `act`.
  - The runner's RSS over a 5-minute stream (0.5×, one request in flight, 2,162 frames at 7.2 fps, none failed):
    305 MB at the start, 256 MB from minute 3 to the end. No growth.
  - Under heavy load (load average 200–700) the flows failed with no stream too (`simctl` timeouts, a sign-in tap
    the app ignored); at a load under 10 they passed 6/6 with and without this change. Rerun on a quiet machine
    before blaming a stream.
- Polling, not `multipart/x-mixed-replace`: a request per frame costs nothing next to the capture on loopback,
  `HTTPServer` sends whole responses, and a poll can be cancelled cleanly. The host side is `ScreenFrames`
  ([§1.3](interfaces.md#13-screen-frames)).

### Known hard problems (budget for them; agent-device's runner is proof they exist)
agent-device's MIT runner (`apple/runner` in their repo, about 120 Swift/ObjC files) is a useful **reference**
for how these were solved. Read it; don't vendor it wholesale.
- Text-entry readiness and focus (keyboard not yet up, secure fields, autocorrect, hardware-keyboard setting).
- System modals appearing asynchronously over the app (permissions, "Save password?", tracking prompt).
- Elements that `snapshot()` misses or reports with odd frames (SwiftUI containers, web views, custom controls).
- Partially obscured elements: scroll-into-view, choosing a hit point inside the visible part, and detecting overlays
  (the resolved-frame fallback must not tap through a sheet).
- The XCUIElement API's wait-for-idle can stall on animated apps. Bound it with timeouts, and fall back (§1.1).
- XCTest waiting for app idle, and main-thread-busy apps that make every command slow.
- XCTest failures, which XCTest records as issues on the running test rather than throwing. The driver must turn
  them into error responses instead of failing its one long-running test or passing silently.
- Orientation, safe areas, and Dynamic Type affecting frames.
- A new app process answers its first snapshot about 3.3 s after it starts (#248, iOS 27.2): with accessibility on,
  as XCTest needs it, the app loads the system's accessibility bundles on its main thread during startup. The system
  apps measured took at least as long, and `clearState` or `XCUIApplication.launch()` don't avoid it. The host waits
  for that answer as part of the launch ([interfaces §1](interfaces.md#1-interfaces)).

### Performance targets (measured in S1, [spike doc](../spikes/01-driver.md))
- Snapshot of a typical screen under 300 ms: ✅ median 52 ms.
- `act(.tap)` round-trip under 250 ms: ❌ ~450–600 ms with animations off. About 330 ms is XCTest's fixed idle wait on
  the public API; accepted (D4).
- Driver cold start under 20 s: ✅ 4.5–12 s.
- Fallback rate on the fixture app under 5%: ✅ 0 of 100 actions.
- Wrong-target taps under an overlay or a layout shift: ✅ 0 (target: zero).
