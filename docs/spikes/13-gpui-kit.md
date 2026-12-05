# Spike — GPUI Kit (longbridge/gpui-kit) as the app's UI foundation

Date: 2026-12-06 · macOS 27.0.1 · Rust 1.100.1 · gpui-kit 0.12.0 (gpui-base, gpui-component 0.12.0) on gpui-pre
0.3.15 (Zed at `a36d485`, 2026-11-29), against [10-gpui](10-gpui.md)'s build of Zed's monorepo GPUI at `1a851b9f`
(2026-12-04). For R-O3 (where GPUI comes from) and R-O4 (own design system or a component library), #281 and #283.

Code in `spikes/rust/gpui-kit/`, its own Cargo workspace: [10](10-gpui.md)'s and [11](11-tokio-gpui-bridge.md)'s
binaries, ported. Only the list changed: the feed is gpui-base's `v_virtual_list` (`Feed` in `src/lib.rs`), and its
rows are accessible (an id, `Role::ListItem`, text in `Text`).

| Command (from `spikes/rust/gpui-kit`) | What |
|---|---|
| `cargo run --release --bin decode_bench` | decode and upload of a mirror frame |
| `cargo run --release --features bench --bin frame_bench` | offscreen draw per frame; `SPIKE_LIST=gpui` uses GPUI's own `list`, `SPIKE_PLAIN=1` the monorepo's rows (no ids or roles) |
| `cargo run --release --bin bridge` | tokio → GPUI handoff and cancellation |
| `cargo run --release --bin mirror_list` | the real window (needs an unlocked screen) |
| `cargo test --release --test feed` | the window driven by gpui-kit's UI tests |
| `cargo run --release --bin crampet-app [--features components]` | [12](12-packaging.md)'s app, for its size |
| `swift ax-dump.swift <pid>` | what a screen reader sees of a running app (needs Accessibility permission) |
| from the repo root: `spikes/rust/gpui-kit/linux-build.sh` | the Linux build in Docker |

**Read with care.** Three things limit these numbers:
- Other workers were building on the machine: the load average was 110–270 throughout. Every comparison below ran
  both builds back to back under the same load, and only the ratios mean much; [10](10-gpui.md)'s quiet-machine
  numbers are in the last column where they exist.
- The screen was locked, as in [10](10-gpui.md), so the real window drew nothing.
- This process has no Accessibility permission. The screen-reader check is still open (see [Left](#left)).

## gpui-pre: who publishes it and what a bump costs

- **Who:** gpui-kit's own CI. `.github/workflows/release-gpui.yml` runs every Monday at 00:00 UTC on macOS: it runs
  `script/bump-gpui.ts` over Zed's main and publishes the `gpui-pre-*` crates (about 20) with a token owned by
  huacnlee (Longbridge). gpui-pre isn't Zed's, and Zed doesn't know about it.
- **It isn't a verbatim copy.** Nine files carry "Modified for gpui-pre" patches:
  - wgpu 30.0.1 and AccessKit 0.25 from crates.io, where Zed uses its own git pins;
  - a facade for the proc macros;
  - the vendored sources that `gpui-pre-macros` reads.
- **Cadence and lag.** 16 releases from 0.3.0 (2026-09-03) to 0.3.15 (2026-11-30), weekly except for one skipped
  week (10-12 → 10-26). Each snapshot is about a day old when it's published, and gets up to a week older before the
  next one.
  - From 0.3.0 to 0.3.15, 235 Zed commits touched `crates/gpui*`.
  - Between 0.3.15's commit and 1a851b9 (5 days), 131 commits landed, 24 of them in GPUI. Two of those matter here:
    - **#67659 (12-01), GPU sprite atlas leaks of images and animations.** gpui-pre 0.3.15 doesn't have it: the
      mirror leaks in every gpui-kit run below.
    - **#66285 (12-04), window creation became asynchronous** (80 files). `open_window` now returns a `Task`. The
      bridge needed a one-line change to build on gpui-pre. `gpui_kit::open_window` takes a non-`'static` closure,
      so it has to change with the next bump.
- **What a bump costs gpui-kit.** It pins gpui-pre exactly (`=0.3.15`, since #3163 on 09-21). Most bump PRs are a
  Cargo.lock refresh:

  | PR | Bump | Size |
  |---|---|---|
  | #3147 | 0.3.6 | +121/−98, 3 files |
  | #3283 | 0.3.7 | +169/−58, 2 files |
  | #3370 | 0.3.8 | +230/−255, 45 files: code adapted to an API change |
  | #3459 | 0.3.9 | +127/−489, 3 files |
  | #3766 | 0.3.11 | +208/−130, 6 files |
  | #4209 | `windows` 0.62, to match gpui-pre | +55/−55, 8 files |

  Plus #4140, to follow gpui-pre's AccessKit upgrade.
- **For us, a gpui-pre bump is two hops:** Zed → gpui-pre (automatic, weekly) → a gpui-kit release (manual, 18 in
  three months). Our pin follows the second. We'd get a Zed fix 1–3 weeks late, sooner only if we pinned gpui-pre
  ourselves ahead of gpui-kit, which its exact pin forbids.
- **If it stops:** the script is open source (TypeScript, in gpui-kit), so we could run it ourselves, or go back to a
  git pin of Zed (today's working assumption). Our own code would see the same GPUI API either way. What we'd lose
  is gpui-kit itself, which only builds on gpui-pre or on Longbridge's fork (`gpui-fast` 0.1.20, the other engine
  gpui-kit supports).

## Numbers, side by side

### Decode and upload (`decode_bench`, p50, same load)
| Frame | gpui-kit | monorepo | monorepo, quiet ([10](10-gpui.md)) |
|---|---|---|---|
| 398×865 JPEG | 0.65 ms | 0.65 ms | 0.60 ms |
| 603×1311 JPEG | 1.35 ms | 1.38 ms | 1.17 ms |
| 603×1311 PNG | 2.58 ms | 2.90 ms | 2.37 ms |
| 1206×2622 JPEG | 4.97 ms | 5.10 ms | 4.28 ms |
| 1206×2622 PNG | 10.42 ms | 12.32 ms | 10.23 ms |
| `smallvec![]` → `RenderImage` | 0 µs, the same buffer | 0 µs, the same buffer | 0 µs |

The same: the image crate does the work, and `RenderImage` is the same type.

### Offscreen draw (`frame_bench`, 1,200 frames each, 2× scale, same load)
Draw p50 / p99 in ms, then RSS after. The budget is 8.33 ms (120 Hz).

| Scenario | monorepo, GPUI `list` | gpui-kit, GPUI `list` | gpui-kit, virtual list | gpui-kit, virtual list, accessible rows |
|---|---|---|---|---|
| static | 0.07 / 0.07 · 46 MB | 0.25 / 0.30 · 56 MB | 0.28 / 5.9 · 383 MB | 0.30 / 9.2 · 402 MB |
| scroll | 0.09 / 0.18 · 46 | 0.35 / 0.99 · 58 | 0.36 / 7.3 · 384 | 0.37 / 9.4 · 404 |
| jump to a random row | 0.23 / 0.50 · 48 | 1.98 / 5.2 · 63 | 2.01 / 24.8 · 386 | 2.01 / 40.0 · 390 |
| mirror 8 fps, 0.33× | 0.07 / 0.27 · 65 | 0.26 / 0.59 · 192 | 0.28 / 10.0 · 501 | 0.30 / 4.3 · 535 |
| mirror 8 fps, 0.5× | 0.07 / 0.59 · 95 | 0.27 / 1.0 · 480 | 0.28 / 3.4 · 811 | 0.30 / 8.7 · 830 |
| scroll + mirror 8 fps, 0.5× | 0.09 / 0.64 · 95 | 0.37 / 3.5 · 614 | 0.41 / 19.0 · 983 | 0.38 / 13.4 · 1,098 |
| a new 1.0× frame every frame | 2.08 / 2.75 · 185 | 3.47 / 47.6 · 888 | 3.39 / 44.8 · 976 | 3.54 / 47.3 · 1,425 |

What's behind the differences:
- **gpui-kit's draw is about 3.5× the monorepo's, but the two aren't drawing the same thing.** gpui-pre paints the
  text headlessly; the monorepo build at 1a851b9 doesn't: its screenshots show the boxes and no glyphs, which is what
  [10](10-gpui.md) called a lower bound. A sample of the gpui-kit run spends its time in `paint_glyph`, glyph
  raster bounds and CoreText's colour-glyph lookup.
  - So gpui-kit's numbers are the closer estimate of a real frame. They still fit: p50 is 0.3 ms with text, and
    2 ms for a jump that lays out and rasterises new rows.
  - The p99s are the machine's load: the monorepo's p99s varied as much between rounds (6.2–9.3 ms on jump).
  - The glyphs going missing between 11-29 and 12-04 could be Zed's #67539 or #67667, which reworked glyph
    painting. That's worth knowing before trusting the monorepo's headless numbers, but it doesn't concern
    gpui-kit.
- **The accessible rows cost nothing measurable:** ids, roles and `Text` give the same p50 as plain rows.
- **The mirror leaks on gpui-pre: 480–1,425 MB against 95–185.** This is Zed's #67659 (above), not gpui-kit:
  `drop_image` called during a window update skips the current window, so every frame's texture stays in the atlas.
  0.3.16 should carry the fix (due 12-07), and gpui-kit gets it on its next bump.
- **The virtual list's cost is its up-front measurement:**
  - `v_virtual_list` needs every row's height before it lays out, and gpui-component's `List` measures one row and
    gives every row its height. A feed of mixed heights has to measure them all, one `layout_as_root` per row,
    again whenever the width changes.
  - Measuring 10,000 rows took 3.5–3.8 s here (under load) and adds about 330 MB that stays: 383 MB against 56 MB
    with GPUI's own `list`, which measures lazily.
  - Per frame, it's as cheap as GPUI's `list`.
  - GPUI's `list` is still there (`gpui_kit::list`), so the feed doesn't need the virtual list. The virtual list is
    for tables and grids, where heights are known.

### tokio bridge (`bridge`, same load)
| Scenario | gpui-kit handoff p50 / p99 | monorepo, same load | monorepo, quiet ([11](11-tokio-gpui-bridge.md)) |
|---|---|---|---|
| realistic, 100/s | 0.053 / 9.1 ms | 0.065 / 13.7 ms | 0.034 / 3.6 ms |
| high, 10k/s (50,000 events) | 0.034 / 7.2 ms, 2,729 updates | 0.041 / 7.1 ms, 2,894 updates | 0.023 / 2.5 ms, 3,130 updates |
| the session fails / panics | view updated 0.04 / 0.06 ms after | 0.08 / 0.71 ms | 0.02 / 0.03 ms |
| the window closes (realistic / high) | tokio task gone 11.8 / 16.0 ms after | 25.5 / 13.1 ms | 9.9 / 7.5 ms |

0 tokio tasks alive after any scenario, on both. The same: the bridge uses only GPUI's executor and entities, which
gpui-kit re-exports unchanged.

### Builds and size
| | gpui-kit | monorepo ([10](10-gpui.md), [12](12-packaging.md)) |
|---|---|---|
| macOS, `crampet-app` stripped | **8.6 MB** with gpui-base only, **16.2 MB** with gpui-kit's defaults (gpui-component and its assets) | 8.2 MB |
| Crates in the tree | 436 | 342 |
| Linux (Docker `rust:1.100`, aarch64) | every binary builds with `--locked` in 4 min 43 s (`-j 3`, under load); `crampet-app` **27.2 MB** stripped with gpui-base only, **35.0 MB** with the defaults; `decode_bench` runs (0.5× JPEG 1.26 ms p50) | builds in 6 min (`-j 4`); 26 MB stripped; 0.5× JPEG 1.27 ms |
| Windows `cargo check --target x86_64-pc-windows-msvc` | passes: every binary, `--features components,bench`. Needs the same stub `llvm-rc` as [10](10-gpui.md) | passes |
| Metal toolchain | not needed: gpui-kit turns on `runtime_shaders` itself | we had to turn on `runtime_shaders` |

gpui-base isn't light on its own:
- It brings lsp-types, markdown, html5ever, a beta ropey, schemars and jiff, for its editor and rich text.
- They link only when used: base-only `crampet-app` is 0.4 MB over the monorepo's.

## What it gives Crampet

- **Text input:**
  - gpui-base has `Input`, `Textarea` and a code `Editor` (selection, undo, IME through GPUI, masks, spelling, an
    accessible value), unstyled. The styling hooks are `InputStyles` and `Styled`.
  - gpui-component wraps them with its theme, plus number and OTP inputs.
  - This is the "hard widget" R-O4 assumed we'd borrow, and it's real: Crampet's Author screen and the
    environments editor need it.
- **Lists:**
  - gpui-base's `v_virtual_list`: known heights, two axes.
  - gpui-component's `List`: one height for every row, with sections, search, load-more, selection, keyboard and
    accessibility roles.
  - Neither fits the agent feed better than GPUI's own `list` (see above).
- **Tables:**
  - gpui-base's `Table` parts are structural (roles, no virtualisation).
  - gpui-component has a virtualised `DataTable`. Not measured.
- **Accessibility:**
  - GPUI itself (both builds) now has AccessKit, macOS through `accesskit_macos`. An element reaches the tree only
    with an id and a role, and text only as `Text`, never as a plain string. gpui-component's controls and `List`
    rows set roles, and the list items set position, set size and selection.
  - gpui-base also patches macOS hit-testing (`install_window_hit_test_forwarder`).
  - **Not verified:** whether VoiceOver reads the feed's rows. `ax-dump.swift` is ready, but this process isn't
    trusted.
  - gpui-pre's test windows never activate AccessKit. Only gpui-fast has the `GPUI_A11Y_ACTIVE=1` switch that
    gpui-kit's own a11y tests use, so on gpui-pre the tree can't be checked in a test.
- **Headless UI tests (M7's gallery and parity checks): yes, for structure; no for pixels.**
  - `tests/feed.rs` opens the spike's window in a `#[gpui_kit::test]`, finds the list and its rows by id, reads
    role, label, bounds and visibility, scrolls the list by a wheel event and checks which rows are drawn after.
    It runs in 0.6 s.
  - `TestWindowExt` also clicks, types, presses keys, hovers and drags, through GPUI's real dispatch.
  - Two catches:
    - An element is found only if it's marked `.test_support()`, a no-op without the feature, so our components
      would carry it.
    - It "does not inspect rendered pixels": a screenshot comparison would still be GPUI's
      `HeadlessAppContext::capture_screenshot`, as `frame_bench` does. That needs the real text system, since the
      test platform's text system doesn't shape text.
- **gpui-base under our own design system (R-O4's assumption): it fits.**
  - Its crate doc says: "Primitives deliberately avoid presentation styles. Layout, positioning, colors, sizing,
    and motion belong to applications or the `gpui-component` façade."
  - Its components are behaviour (focus, keyboard, roles, state) with `Styled` and per-state style hooks
    (`ButtonStyles`, `InputStyles`).
  - `SemanticThemeTokens` is an optional token set (colours, radius, spacing, typography, shadow) that we don't have
    to use. Our `Space` scale and tokens would sit on top.
  - What we'd take on is gpui-base's whole crate and its release cadence, even for one widget.
- **Licence:** every gpui-kit crate and gpui-pre is Apache-2.0. It's compatible with our MIT, but a release has to
  carry their NOTICE and licence text (D55's packaging).

## Recommendation, for the owner to decide

**R-O3 (where GPUI comes from): keep the working assumption, a git pin of Zed.** Pinning gpui-pre is the
alternative, and it's sound engineering; what it costs:
- *For gpui-pre:*
  - semver-published crates;
  - a weekly snapshot we'd bump with one line;
  - no `[patch]` block;
  - builds without the Metal toolchain out of the box;
  - Linux, Windows and the web on the same snapshot.
- *Against gpui-pre:*
  - a second party between us and Zed, which isn't Zed's and could stop or slip (it already skipped a week);
  - small patches of its own over Zed's sources;
  - at least a week's lag on fixes we'd want. This week's atlas leak is the example: the live mirror depends on it.
- Under gpui-kit, gpui-pre is pinned exactly, so we'd follow gpui-kit's bumps, not Zed's.
- A git pin keeps fixes a `rev` change away, and a breaking change like the async `open_window` is ours to adapt
  to on our schedule.
- Flag: if the owner takes gpui-kit (below), R-O3 is decided with it. gpui-kit only builds on gpui-pre or
  gpui-fast.

**R-O4 (own design system or a component library): keep the working assumption, with the borrowing narrowed.**
- Own tokens and components.
- GPUI's own `list` for the feed (the measurements favour it).
- **gpui-base** (not gpui-component) as the candidate for the hard widgets: text input first, perhaps `Table`
  and the virtual list for grids.
- But gpui-base can't be taken without gpui-pre, so borrowing it means accepting R-O3's gpui-pre trade-offs. The
  owner chooses between:
  1. **Git pin of Zed, no gpui-kit** (today's assumption). We write text input ourselves, or port gpui-base's input
     module (Apache-2.0, 25 files and about 33,000 lines under `input/base` and `input/input`, so a port is a real
     job) onto our GPUI.
     - Most control over GPUI.
     - The most UI code to own.
  2. **gpui-pre through gpui-kit, gpui-base only** (no `component` feature).
     - We get input, focus, roles, the UI-test harness and a 0.4 MB larger app.
     - GPUI arrives a week or more behind Zed, on Longbridge's schedule.
     - We add 90-odd crates.
  3. **gpui-kit with gpui-component.** Fastest to screens, but its look isn't ours. The app grows to 16 MB, and it
     goes against "the app is its own design reference" (D67).
- Option 2 is the one worth a second spike if the owner wants it: port the Author screen's prompt field to
  gpui-base's `Input` behind our tokens, and run [10](10-gpui.md)'s real-window numbers on both stacks on an
  unlocked Mac.

## Left
- **The real-window numbers** on an unlocked Mac (and later on Linux and Windows with a display):
  - `cargo run --release --bin mirror_list` here and in `spikes/rust/gpui`;
  - with `SPIKE_LIST=gpui` for GPUI's list.
- **The screen-reader check:**
  1. Grant the terminal Accessibility permission.
  2. Run `cargo run --release --bin mirror_list`.
  3. While it runs, `swift ax-dump.swift $(pgrep -n mirror_list)` should print `AXList` "Agent feed", with the rows
     under it and their text.
  4. Then try VoiceOver on it.
- **Rerun on gpui-pre 0.3.16** (12-07) once gpui-kit bumps to it, to confirm the atlas leak is gone.
- **Quiet-machine reruns:** every number here ran under load.
