# 0015 — Packages and apps: the repo's layout
Status: Accepted · Date: 2026-10-21 · Amends the location and name of [ADR-0014](0014-macos-ui-package.md)'s package · Amended by [ADR-0018](0018-rust-rebuild-with-gpui.md) (2026-12-05): the Rust layout

## Context
The repo root is the core SwiftPM package (`Package.swift`, `Sources/`, `Tests/`), and everything else lives
inside it: the Mac app, the drivers, the fixtures, the docs. That has costs:
- Opening the root in Xcode opens the package, which lists every folder as its content; the Mac app isn't there.
  `Crampet.xcworkspace` (#154) brings the projects together, but the core package still shows the whole repo.
- What builds the products sits at different depths and under colliding names: the core package and the app project
  are both `Crampet`. The UI package is `CrampetMac` inside `apps/macos/`, and the app project will be
  `CrampetMac` too. The CLI is a target of the core package, while the Mac app is a project of its own.
- Nothing but review keeps the CLI to Engine's public API (boundary 1). It imports Device, Execution, Flows,
  Projects and Persistence directly, and `RunHandle.folder` exposes Persistence's `SessionFolder`.

A future iOS app (`apps/ios`) and Android driver (`drivers/android`) need a place that reads as obviously as the
Mac app's.

## Decision
Libraries live in `packages/`, products in `apps/`. Each is its own SwiftPM package or Xcode project, and they
depend one way: apps on packages, never the reverse.

```
packages/
  core/                 package Crampet: every module (Primitives … Engine) and their tests; Linux-buildable
                        modules as today (boundary 10). Was the repo root.
  ui/                   package CrampetUI: DesignSystem, Workspace, Features, Tests/, Fixtures/sessions/
                        (ADR-0014's package; was apps/macos/CrampetMac)
apps/
  macos/                CrampetMac.xcodeproj: target and scheme CrampetMac, product Crampet.app
                        (app.peppe.Crampet); CrampetMac/ holds the composition root
  cli/                  package CrampetCLI: the `crampet` executable and its tests; depends on packages/core
  ios/                  later
drivers/ios/            CrampetDriver.xcodeproj (android/ later), unchanged
fixtures/ spikes/ docs/ scripts/   unchanged
Crampet.xcworkspace     core, ui, the CrampetMac project, cli, CrampetDriver, SampleApp, one entry each
```

- **Module names don't change** (ADR-0010): `CrampetEngine`, `CrampetDesignSystem`, `crampet`… Only package
  locations and package names do. SwiftPM names a path dependency after its folder, so products are referenced as
  `.product(name: "CrampetEngine", package: "core")`.
- **The CLI uses core's products** like any app: Engine's API plus the domain values it prints (`Execution`,
  `Flows`, `Projects`, `Device`, `Primitives`). Persistence stays internal to core: Engine's API stops exposing
  its types, so `RunHandle.folder` is Engine's own `SessionFiles` (its log and artifacts).
- **`ui` depends on core's products, not on protocols mirrored from it.** Its Workspace keeps the narrow protocols
  the app target injects `Engine` into (`SessionEvents`, `ProjectOpening`). Those are there for tests and the
  seam, not to cut the compile-time dependency, which would take mirror types of `SessionEvent` and `RunProgress`
  and undo D61.
- **Each package and project builds on its own**, from its folder or with `--package-path`/`-project`. The workspace is
  for working in Xcode, where everything shares one DerivedData and core compiles once.
- **Commands:** `swift build|test --package-path packages/core`, `packages/ui`, `apps/cli`. `scripts/crampet` runs
  the CLI from anywhere in the repo (`swift run --package-path apps/cli crampet "$@"`). The Linux scripts run in
  `packages/core`.

## Alternatives considered
- **Keep the root package** and only reorganise the apps: the least churn, but the core package keeps listing the
  whole repo in Xcode, and the root keeps mixing the package with everything else.
- **`core/` at the top level, with the CLI inside it:** one build tree and one `swift test` for engine and CLI.
  But the CLI stays outside the apps/packages split and its boundary stays a matter of review. A later move would
  cost the same as this one.
- **A `ui` package that doesn't depend on core**, behind runtime DI, to avoid compiling core twice: it needs mirror
  types of what the screens show, mapped in the app target. That means two copies of the session model and fixtures
  that no longer decode what Engine writes (D61).
- **Other names:** `crampetOS` for the app folder reads as an operating system. `CrampetMacKit` or `CrampetMacUI`
  for the UI package would keep "Mac" in a package a future iOS app may partly share.

## Consequences
- **Build trees:** with SwiftPM on the command line each package has its own `.build`, so core compiles once per
  package on a first build. The UI package took about 40 s from clean on the owner's Mac, core included;
  incremental builds after that. CI caches each package's `.build`, or builds and tests through the workspace with
  `xcodebuild`.
- **No SwiftPM dependency by URL:** without a `Package.swift` at the root, another package can't depend on
  Crampet's git URL. Crampet ships an app and a CLI, not a library, so nothing is lost.
- **Distribution (M5):** the release pipeline builds `apps/cli` and `apps/macos`; a Homebrew formula or the app's
  `Contents/Helpers/crampet` install the same binary. The installed layout (D55: the driver next to the executable)
  doesn't change.
- **One-off path changes:**
  - code that finds the checkout through `#filePath`: `DriverBuild+Sources` (the driver's sources in a checkout,
    for development), six test files (the fixture app), `SessionReplay.fixture`
  - the Xcode projects' package references: the app's, the driver's, `ui`'s
  - CI, `scripts/`, the workspace, AGENTS.md (layout, commands), the README, docs/02, docs/09, ADR-0014, D59 and D61
- **Engine's API:** `RunHandle.folder` changes type (08-interfaces).
- **ADR-0014** stays in force; its package moves to `packages/ui` and is renamed `CrampetUI`.
- **Order:** the move is one PR of history-preserving `git mv`s plus the path changes, landed when no other PR is
  open on `Sources/` or `drivers/` (#147, driver frames, is). It supersedes PR #158. Git follows the renames when a
  later branch rebases, but a branch that adds files under `Sources/` has to move them by hand.

## Validation
The move lands and these pass without the root `Package.swift`:
- `swift test` in each of `packages/core`, `packages/ui` and `apps/cli`
- the Linux scripts in `packages/core`
- `xcodebuild` on the app and driver projects and on the workspace

In Xcode, the workspace shows each package with only its own files. It was wrong if:
- the extra build trees make CI or local work noticeably slower than the caching above can recover;
- the CLI keeps needing core's internals through new products. That would mean it belongs back inside core.
