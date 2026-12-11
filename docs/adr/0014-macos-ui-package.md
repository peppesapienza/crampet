# 0014 — A local package for the Mac app's UI
Status: Superseded by [ADR-0018](0018-rust-rebuild-with-gpui.md) · Date: 2026-10-19 · Amended 2026-11-13: an `AgentFeed` module beside DesignSystem holds the
domain-free agent feed components, which the Author and Heal screens share · Amended 2026-10-20: the package moved from `apps/macos/` into
`apps/macos/CrampetMac/`, as Xcode lists no local package that shares the project's folder (#154) · Location and
name amended by [0015](0015-packages-and-apps-layout.md): `packages/ui`, package `CrampetUI`
Superseded 2026-12-05: the UI is GPUI crates, and the package was deleted at the cutover.

## Context
The Mac app is a thin SwiftUI front-end over the `Engine` actor (boundary 1). Its screens are projections of
session event logs (09-macos-app), reduced into view state by pure functions that need unit tests. Until now its
code was planned as folders in the Xcode app target (`Features/`, `Shared/`). That has three costs:
- nothing stops a design-system view from importing `Engine`, or a reducer from importing SwiftUI
- every preview rebuilds the whole app
- reducer tests need an Xcode test target instead of `swift test`

The root package holds all behaviour and is partly Linux-built (boundary 10). SwiftUI targets there would be
compiled by every `swift build`, CLI included, and would have to be kept out of the Linux scripts.

## Decision
Add a second SwiftPM package, **`CrampetUI`**, at `packages/ui/Package.swift` (ADR-0015; macOS 27, Swift 6, strict concurrency),
which the Xcode project references locally, as it references the root package. Module names follow ADR-0010
(`Crampet` + folder):

| Target | Module | Holds | Depends on |
|---|---|---|---|
| `Sources/DesignSystem` | `CrampetDesignSystem` | Tokens (colors with dark and light values, D57; type on `Font.TextStyle`, D58; spacing, radii), styles and domain-free components, a gallery that previews them | SwiftUI |
| `Sources/Workspace` | `CrampetWorkspace` | Per-window `@Observable` models, view states with pure reducers over session entries, a narrow service protocol per feature with `Engine`'s conformance to it, replay services and fakes for previews (D61). No views | Observation, `CrampetEngine`, the domain modules whose values it shows (read-only) |
| `Sources/AgentFeed` | `CrampetAgentFeed` | Domain-free components of an agent session's feed: messages, traces, review cards, a checklist, a docked composer, with a gallery | DesignSystem |
| `Sources/Features` | `CrampetFeatures` | The screens, one folder each | DesignSystem, AgentFeed, Workspace |

- **The app target** (`apps/macos/CrampetMac/`) keeps only the composition root: it builds the `Engine`, declares the
  scenes (`WindowGroup(for:)` per checkout, D60; `Welcome`; `Settings`) and the menu commands, and hands the live
  services to the models.
- **Tests:** `Tests/WorkspaceTests` runs the reducers over recorded `events.ndjson` files in `Fixtures/sessions/`
  with Swift Testing. View tests come later.
- **Rules:** views render state and send intents, nothing more (no use-case logic: boundary 1).
  `CrampetDesignSystem` and `CrampetAgentFeed` never import `Engine` or a domain module. Only the composition root
  and `Workspace`'s conformances name `Engine` itself.

## Alternatives considered
- **Folders in the app target**: simplest, but none of the three costs above go away.
- **Targets in the root package**: one package and one `swift test`, but the CLI and every `swift build` would compile
  SwiftUI, and the Linux scripts would have to exclude the targets.
- **One target per feature**: the strongest isolation, but about ten targets for one developer at this stage. A
  feature can move into its own target later without changing the layers.
- **The Composable Architecture or a similar framework**: adds a dependency (AGENTS.md keeps them few) for what
  `@Observable` and pure reducers already do here.

## Consequences
- `09-macos-app.md`'s structure section describes this package. Once it exists (App-0, #39), AGENTS.md's
  formatting and build commands include `packages/ui/Sources` and `packages/ui/Tests`.
- CI builds the app through `xcodebuild` as before, and runs `swift test --package-path packages/ui` for the
  reducers.
- The design system can be previewed and reviewed on its own (the gallery), before any screen exists.
- `Engine` gains no protocols of its own: the seam is owned by the app (`Workspace`), as ports are owned by the
  context that needs them (ADR-0010).

## Validation
App-0 (#39): the package builds, the app links it, a reducer test over a recorded run log passes with
`swift test --package-path packages/ui`, and a preview of the gallery renders. Signs this was wrong: features keep
needing each other's internals, or previews stay slow because `Features` grows too large. That would be the time to
split per feature.
