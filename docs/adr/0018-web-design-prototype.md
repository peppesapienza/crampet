# 0018 — The Mac app's design prototype is a web app in the repo
Status: Accepted · Date: 2026-11-02 · An exception to [ADR-0001](0001-all-swift-core.md)'s "everything is Swift", for a
design tool only

## Context
The SwiftUI app follows a design prototype: the [Crampet for Mac](https://claude.ai/artifact/523RPnAv3RCSfPe5gXnWMZ)
artifact, one hand-written 160 KB HTML file (AGENTS.md calls it "the prototype"). It has three problems:
- **It isn't in the repo.** Changes to it aren't reviewed, versioned or linked to issues, and an agent edits it
  through the Artifact tool rather than a diff.
- **Its tokens are a second copy.** Its CSS variables were copied into `Colors.xcassets` by hand. The colours still
  agree, but the rest has drifted: the artifact draws controls at a 7 px radius and badges at 5 (`Radius.control` 6,
  `Radius.badge` 4), sets text at 12.5, 11.5 and 10.5 px where the app uses the system's text styles (13, 12, 11;
  D58), pads by 9, 11, 22 and 26 px off the 4 pt scale, tints status washes at 9–12 % (`wash` is 12 %), and has a
  `hover` colour the app doesn't (it uses `raised`).
- **Its data is invented.** Its sessions are hand-written examples, so it can show states the app never reaches and
  miss ones it does (a boot timeout, an orphaned run, a cancelled one: `packages/ui/Fixtures/sessions`).

## Decision
**`apps/prototype` is a Next.js app, styled with Tailwind and shadcn/ui, that is the prototype.** The artifact URL
becomes its published static export.

- **A design tool, never a product.** Nothing ships it, no Swift package, app or CLI depends on it, and no
  build of theirs runs it. It is the one place outside `spikes/` where code isn't Swift; anything Crampet does at run
  time stays in Swift (boundary 1 and ADR-0001 are unchanged).
- **One source of tokens, generated one way:** see [Tokens](#tokens).
- **Real data, projected by the app's own reducers** (owner, 2026-11-02). `PrototypeExportTests` (packages/ui)
  runs each recorded session in `packages/ui/Fixtures/sessions` through the Workspace reducer and the screens' own
  wording (a sidebar row's title, age and status line), adds the fixture app's checkout from its `crampet.yaml`, and
  checks the result against the committed `Fixtures/sessions/projected.json`. The prototype renders that file at
  build time and never reads an event log itself. The test fails when the file is stale; dates are worded in UTC and
  `en_US`, so it is the same on every Mac. No hand-written mock data, and no second projection in TypeScript that
  could disagree with the app on a state. A screen whose sessions have no recording yet (authoring until M2's
  sessions are recorded, healing until M4's) waits for one.
- **The window and a design-system page** (owner, 2026-11-02): the clickable app window, and a page of the tokens
  and components generated from `tokens.json`. The artifact's prose sections (evidence, agents, architecture,
  decisions, phasing) are dropped: `docs/` and the ADRs already hold them.
- **An app, as the window is** (owner, 2026-11-03). Each screen is an App Router route (`/flows`, `/runs`,
  `/runs/<session>`, `/agents/claude-code`), and the root layout is the project window, so the sidebar, toolbar and
  inspector stay while the page changes, and a link opens a screen. The export has a folder per route.
- **Checked like the rest.** `scripts/check.sh` gains a `prototype` check (install from the lockfile, lint,
  typecheck, build) that runs when `apps/prototype/`, the tokens or `projected.json` change, and a `tokens` check
  (below). `apps/prototype` stays out of the Swift format paths.
- **Published by hand.** `pnpm build` writes the static export to `apps/prototype/out/`, which is published to the
  artifact's URL with the Artifact tool, so the link in AGENTS.md and in code comments keeps working. Nothing
  publishes it automatically. Served under a path of its own, the export is built with that path in
  `PROTOTYPE_BASE_PATH`, since Next.js writes its links and assets from the site's root.
- **Ported, not redesigned.** The first PR builds the shell (sidebar, page, inspector) to the artifact's look; each
  screen follows in its own PR.

### Tokens
**A `tokens.json` generates both sides; the generator is Swift** (owner, 2026-11-02).

```
packages/ui/Tokens/tokens.json         the source: colours (light, dark), wash opacity, space, radii, strokes,
                                       type sizes, each with a one-line description
scripts/generate-tokens.swift          writes the generated files below; --check writes nothing and fails if
                                       any differs from the committed one, or a colorset isn't in the JSON
  → packages/ui/Sources/DesignSystem/Resources/Colors.xcassets/*.colorset   (generated, committed)
  → packages/ui/Sources/DesignSystem/Tokens/Tokens+Generated.swift          Space, Radius, Stroke, wash
  → apps/prototype/src/styles/tokens.css                                    CSS variables (light, .dark),
                                                                            Tailwind's @theme with only these
```

- **Why a JSON and not the asset catalog:** the catalog holds only colours. Space, radii and strokes are Swift
  source (`Space.swift`, `Radius.swift`), so "catalog to Tailwind" would mean parsing Swift or leaving half the tokens
  out of the check.
- **Why the generator is Swift:** it's the language every contributor has, it runs with `swift` and no install,
  and the Swift side, the one that ships, never depends on Node.
- **Type sizes** name the system's text styles with their macOS sizes (body 13, callout 12, caption 10, headline 13
  bold, title2 17, largeTitle 26). The Swift side keeps using the styles (D58), so nothing is generated for it;
  a `packages/ui` test checks that each style's point size is the one `tokens.json` gives, so a macOS release that
  changes one fails the check.
- **Doc comments** come from each token's description, so `Color+Tokens.swift`'s comments move into the JSON.
- **The values are the app's** (owner, 2026-11-02): where the artifact disagrees with the Swift tokens (see Context),
  `tokens.json` takes what the app ships and the prototype snaps to it. The artifact's 7 and 5 px radii, half-pixel
  text, off-scale padding, per-status washes and `hover` colour are dropped, not added.
- **Drift check:** `scripts/generate-tokens.swift --check`, run by `scripts/check.sh` as `tokens` when
  `tokens.json`, a generated file or the generator changes. A hand edit to a colorset or `tokens.css` fails it.

### Dependencies
Pinned to exact versions in `apps/prototype/package.json`, with the lockfile committed:
- **Runtime:** `next`, `react`, `react-dom`.
- **Styling:** `tailwindcss` and `@tailwindcss/postcss`. shadcn/ui isn't a package: its CLI copies components into
  `src/components/ui`, which bring `radix-ui`, `class-variance-authority`, `clsx`, `tailwind-merge` and
  `lucide-react`.
- **No web fonts.** The app's type is the system's (D58), so the prototype sets SF Pro and SF Mono through the
  system font stack; the artifact's Geist display font goes with the app's tokens winning.
- **Tooling:** `typescript`, `@types/react`, `@types/react-dom`, `@types/node`, and `@biomejs/biome` to lint and
  format (owner, 2026-11-03: not eslint). One binary does both, as `swift format` does for the Swift side, with its
  React and Next.js rules on; eslint needed `eslint-config-next`, whose plugins held eslint and TypeScript back a
  major version.
- **Package manager** (owner, 2026-11-02, amended 2026-11-03): pnpm, its version pinned in `packageManager`. pnpm
  reads the field and runs that version itself, whatever version is installed, so corepack isn't needed (Node 25
  stops bundling it, and corepack 0.34 can't run pnpm 12, which ships as a binary). Node's version is in
  `apps/prototype/.nvmrc`, for nvm.

## Alternatives considered
- **Keep the artifact as the prototype:** no new language, but it stays unreviewed, a second copy of the tokens, and
  invented data.
- **A SwiftUI gallery or previews as the prototype:** one language, and the gallery already previews the tokens. But
  a prototype is where a design is tried before it's built; a design tried in SwiftUI is already the build, and the
  artifact's link can't show it.
- **The asset catalog as the source, generating Tailwind:** no new file, but only colours; see Tokens.
- **The prototype projecting the event logs in TypeScript:** no Swift changes, but a second copy of the reducers.
- **A JS generator (Style Dictionary) writing both sides:** a mature tool, but the Swift side would then depend on
  Node to change a colour.
- **Vite with React in place of Next.js:** a smaller tool, but routes and layouts would need a router added;
  Next.js has them, is what shadcn/ui documents first and what the owner asked for.
- **One page with the screen in the URL's hash:** the export publishes as one file, but the shell becomes a router
  of its own, and a screen isn't a page a layout wraps.
- **oxlint in place of Biome:** more of eslint's rules, but it doesn't format, so a formatter would be a second tool.

## Consequences
- Contributors who touch the prototype need Node and pnpm; no one else does.
- A token changes in `tokens.json` and nowhere else; the app and the prototype pick it up from one generator run.
- The ported prototype differs slightly from today's artifact wherever the artifact strayed from the app's tokens.
- The prototype's screens and the app's reducers both read the recorded sessions, so a new state shows up in both
  once a session records it.
- The artifact becomes a build output. Edits to it through the Artifact tool are lost at the next publish.
- A change to a reducer or to a screen's wording of a session records `projected.json` again
  (`CRAMPET_RECORD_PROJECTION=1`), or the `ui` check fails.
- Measuring the text styles for `tokens.json` found `caption` is 10 pt and `headline` bold on macOS, where the
  comments said 11 and semibold; the comments now say what the test checks.

## Validation
- The `tokens` check fails on a hand edit to a colorset and to `tokens.css`, and passes after a regeneration.
- The export, published to the artifact's URL, renders with its assets and fonts, its links between screens work,
  and the existing link opens it.
- The shell, side by side with the current artifact in both themes, differs only where it takes the app's tokens.
