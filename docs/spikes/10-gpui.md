# Spike #267 — GPUI: a long list and the live mirror

Date: 2026-12-05 · macOS 27 (Apple silicon, Liquid Retina XDR at 120 Hz) · Rust 1.100.1 · GPUI from Zed at
`1a851b9fd32756e5652e08bbdf3677bc96ee58c0` (main, 2026-12-04).
Code in `spikes/rust/gpui/` (its own Cargo workspace, outside the root one). Reproduce from that folder:

| Command | Needs | What it measures |
|---|---|---|
| `cargo run --release --bin decode_bench` | nothing | a mirror frame's decode, conversions and the copy into a `RenderImage` |
| `cargo run --release --features bench --bin frame_bench` | nothing (headless Metal) | the cost of each frame of the window, offscreen; screenshots in `target/` |
| `cargo run --release --bin mirror_list` | an unlocked screen | the real window: frame intervals at the display's rate, frame → paint latency, RSS. `SPIKE_SECONDS`, `SPIKE_PHASES`, `SPIKE_DROP=0` |

**Read with care.** The Mac was shared with other agents' builds (load average 70–360 during most runs, ~2 at
best), and **its screen was locked for the whole session**. macOS marks every window occluded while the screen is
locked, and GPUI's Mac backend doesn't draw an occluded window, so `mirror_list` rendered its first frame and no
more: its frame-interval and frame → paint columns are still to be measured (see "Left"). `frame_bench` stands in
for it with GPUI's own headless context.

## Where GPUI comes from (R-O3)

| Source | State on 2026-12-05 |
|---|---|
| crates.io `gpui` | 0.2.2, published 2025-10-22: 13 months behind Zed. Owned by Zed's team |
| `zed-industries/gpui` | one commit, a README saying "See you in a few weeks". No code |
| crates.io `gpui-pre` | weekly snapshots of Zed's GPUI (0.3.15 = a Zed commit of 2026-11-30), published by gpui-component's maintainer (Longbridge), not by Zed |
| Zed's monorepo, `crates/gpui` | current. Split into `gpui` plus `gpui_platform` (the `application()` constructor) and per-OS crates (`gpui_macos`, `gpui_linux`, `gpui_windows`, `gpui_wgpu`) |

**Pinned: Zed's monorepo at `1a851b9f` as a git dependency** (`gpui` and `gpui_platform`). It is the only
first-party source that's current. Costs, all measured here:
- The first `cargo fetch` clones Zed (~1.5 min); the first release build of GPUI takes ~2 min on this Mac.
- Zed's root `[patch.crates-io]` doesn't reach a downstream workspace. GPUI needs three of them copied
  (`async-task`, and on Linux `calloop`, `khronos-egl`), and every bump has to re-copy them.
- GPUI builds its Metal shaders with Xcode's Metal Toolchain, which Xcode 27 ships as a separate download
  (`xcodebuild -downloadComponent MetalToolchain`). The spike uses GPUI's `runtime_shaders` feature instead, which
  compiles them at launch. A release build should install the toolchain and drop the feature.
- Windows release builds compile HLSL with `fxc.exe` (Windows only), and the manifest with `llvm-rc`/`rc.exe`.
  Cross-checking from a Mac needs a stub (below); building for Windows needs a Windows host.

R-O3's working assumption named Zed's standalone repo, which has no code yet. Switching to it when it ships is a
one-line change. `gpui-pre` would give crates.io versions and is what `gpui-component` needs (below), but it's a
third party's republish. **Owner call**, flagged rather than taken.

## Results

### Decoding a frame (`decode_bench`, 200 rounds; load ~70–100)
The driver sends JPEG at quality 0.6; the fixture's recorded frames are 0.33× (398×865). The other rows are the same
frames resized and re-encoded.

| Frame | Format | KB | Decode p50 / p99 (ms) | RGB → RGBA (ms) | R/B swap (ms) | Into a `RenderImage`: `from_elem` / `smallvec![]` (µs) |
|---|---|---|---|---|---|---|
| 398×865 (0.33×) | JPEG | 19 | 0.60 / 1.46 | 0.04 | 0.12 | 24 (copy) / 0 (move) |
| 603×1311 (0.5×) | JPEG | 35 | 1.17 / 1.36 | 0.08 | 0.28 | 46 / 0 |
| 603×1311 | PNG | 127 | 2.37 / 3.47 | 0.09 | 0.28 | 53 / 0 |
| 1206×2622 (1.0×) | JPEG | 113 | 4.28 / 4.92 | 0.38 | 1.11 | 256 / 0 |
| 1206×2622 | PNG | 379 | 10.23 / 23.52 | 0.48 | 1.18 | 323 / 0 |

- **Decoding is cheap.** A 0.5× JPEG costs ~1.5 ms in all, on a background thread, at 8 fps: about 1% of one core.
  Even full-size frames at 30 fps would be ~17% of a core. PNG is 2× slower to decode and 3.5× bigger: keep JPEG.
- **Copies on the way in.** The decoder gives RGB; GPUI wants BGRA, so there's one widening copy and an in-place
  swap. The buffer then *moves* into the `RenderImage` (same pointer before and after) when built with
  `smallvec![frame]`. **GPUI's own decode path (`decode_static_image`, used by `img()` for bytes) builds it with
  `SmallVec::from_elem(frame, 1)`, which clones the frame**: a second full copy of every frame. Decode ourselves.
- **The last copy is the upload.** Painting a new image id copies its pixels into the sprite atlas (a Metal
  texture). No public API lets a frame skip it. On macOS only, `Window::paint_surface` draws a `CVPixelBuffer`
  directly, which ImageIO could decode into; it isn't portable, and at 0.5× and 8 fps the copy isn't worth it.

### Each frame of the window, offscreen (`frame_bench`, 1,200 frames per row; Retina scale 2; load ~70)
GPUI's `HeadlessAppContext` with the platform text system and the headless Metal renderer: `window.draw` (layout,
prepaint, paint, atlas uploads) per frame, with the same rows and layout as `mirror_list`. The list is GPUI's
variable-height `list` over 10,000 rows of four kinds (wrapped prose, a user bubble, monospace traces of 1–12
lines, checklists).

| Scenario | Draw p50 / p99 / max (ms) | Draws over 8.33 ms | GPU render + readback (ms, p50) | RSS (MB) |
|---|---|---|---|---|
| nothing changes | 0.06 / 0.08 / 0.2 | 0 | 6.4 | 75 |
| scroll, 4,000 px/s | 0.09 / 0.19 / 0.4 | 0 | 6.1 | 76 |
| jump to a random row each frame | 0.21 / 0.47 / 0.6 | 0 | 6.2 | 78 |
| mirror 8 fps, 0.33× | 0.07 / 0.32 / 0.6 | 0 | 6.7 | 97 |
| mirror 8 fps, 0.5× | 0.07 / 0.61 / 0.9 | 0 | 6.8 | 134 |
| scroll + mirror 8 fps, 0.5× | 0.09 / 0.68 / 0.8 | 0 | 6.6 | 134 |
| a new 1.0× frame every frame | 2.11 / 2.54 / 3.2 | 0 | 6.8 | 243 |

- **These are lower bounds.** In the headless context GPUI lays text out (row heights are right) but paints no
  glyphs: the screenshots show the rows' boxes and the mirror's frames, no text. So glyph rasterisation isn't in
  the draw times. Zed's own visual tests use a real window instead.
- Even so, they say where the time goes: the list's layout is far under budget, measuring unmeasured rows on a jump
  costs ~0.2 ms, and a new mirror frame costs ~0.5 ms at 0.5× (its atlas upload) and ~2 ms at full size.
- The GPU column renders a scene and reads 2400×1600 pixels back, so it's an upper bound for presenting one.
- **Memory**: the atlas keeps up to 64 MB of images that are no longer painted before it evicts them
  (`MAX_INACTIVE_IMAGE_ATLAS_BYTES`). Calling `cx.drop_image(old)` when a frame is replaced frees its tile
  straight away; the mirror should do that. `mirror_list` measures RSS with and without (`SPIKE_DROP=0`).

### The real window (`mirror_list`)
Not measured: the screen was locked. Its decode columns agree with `decode_bench`; its mirror pipeline (a producer
thread at the driver's rate, newest-wins coalescing, decode on GPUI's background executor, swap the image,
`drop_image` the old one) ran 26/26 frames at 8 fps and 192/192 at 60 fps into the entity, with 13 coalesced at 60
fps, and RSS stayed between 45 and 96 MB.

## Widgets and gaps (R-O4)

What the Swift app uses (counts of uses in `packages/ui/Sources`) against what GPUI and `gpui-component` 0.12 give:

| Need | Swift uses | GPUI core | gpui-component |
|---|---|---|---|
| Virtual list, mixed heights | `LazyVStack`, `List` | `list` (variable, measures lazily), `uniform_list` | `list`, `table` (virtualised) |
| Text field, secure field, editor | 16, 2, 1 | **none**: a 900-line example builds one on `EntityInputHandler` | `input` (single and multi-line, number, OTP) |
| Selectable text | `.textSelection` ×29 | **none** outside Zed's editor | `text` (selectable) |
| Pickers, toggles, menus, context menus | 14, 2, 2, 2 | native app menus (`set_menus`) only | `select`, `switch`, `checkbox`, `menu`, context menu |
| Sheets, alerts, popovers, tooltips | 11, 7, 1, `.help` ×31 | `anchored`, `deferred`, tooltips on `div` | `dialog`, `sheet`, `popover`, `notification` |
| ⌘K palette | — (planned) | actions + key bindings | `command` |
| Split view, inspector, toolbar | 1, 39, 6 | flex layout; no native toolbar | `resizable`, `dock`, `sidebar`, `title_bar` |
| Progress | 11 | none | `progress`, `spinner`, `skeleton` |
| Markdown / attributed text | 4 | `StyledText` with highlights | `text` (markdown) |
| Accessibility | `.accessibility*` ×42 | **AccessKit on macOS, Windows and Linux**: `.role()`, `.aria_label()`, actions (example `a11y.rs`) | builds on it, `live_region` |
| Multiple windows | 9 | yes | — |
| Video replay (D62) | — | none; `paint_surface` on macOS only | none |

- **Accessibility exists but is opt-in per element.** The spike's rows carry no roles, so a screen reader would see
  nothing of the feed. Checking VoiceOver, Narrator and Orca needs an unlocked machine on each OS (left).
- **`gpui-component` 0.12 depends on `gpui-pre =0.3.15`, not on Zed's git**, so it can't be mixed with the pinned
  revision: taking it means taking `gpui-pre` as the GPUI source (R-O3), or forking it. It covers every hard widget
  above (input, selectable text, menus, dialogs, tables). Without it, text input alone is the M7 item to budget for.

## Linux and Windows

- **Linux (aarch64, Docker `rust:1.100`)**: `cargo build --release --locked --bins` builds all three binaries
  (6 min, `-j 4`) with `libxkbcommon-x11-dev libwayland-dev libx11-xcb-dev libxcb1-dev libfontconfig-dev
  libfreetype-dev libvulkan-dev`, and `decode_bench` runs there (0.5× JPEG decode 1.3 ms p50). Two gotchas: the
  target dir has to be on a Docker volume, not the bind-mounted repo (rustc died with SIGBUS mmapping it), and 8 jobs
  ran the 8 GB VM out of memory. No window ran: there's no display.
- **Windows**: `cargo check --bins --target x86_64-pc-windows-msvc` passes, with a stub `llvm-rc` on `PATH` (check
  doesn't link, so the empty resource is never used). A release build needs `fxc.exe`, so a Windows host.

## Conclusion
**GPUI carries both screens on paper; the real-window numbers are still owed.**
1. The mirror's work is small: ~1.5 ms to decode a 0.5× frame off the main thread and ~0.5 ms to upload it, against
   a frame every 125 ms. Decode ourselves into a moved buffer (not `img()` on bytes, which copies twice), and
   `drop_image` each replaced frame.
2. The list lays out 10,000 mixed-height rows lazily, well within a 120 Hz frame even when jumping, glyphs aside.
3. The gap is widgets, not drawing: text input, selectable text, menus and dialogs. Decide R-O4 together with R-O3,
   since `gpui-component` fixes the GPUI source.

## Left
- **The real-window numbers.** Fill in frame intervals, dropped frames (intervals over 1.5× the p50), frame →
  paint latency and RSS, with and without `drop_image`, from `spikes/rust/gpui`:
  - macOS, unlocked, window on the 120 Hz built-in display: `cargo run --release --bin mirror_list`, then
    `SPIKE_DROP=0 cargo run --release --bin mirror_list` (add `SPIKE_SECONDS=30` for a longer run).
  - Linux, on a desktop session: the packages in "Linux and Windows", then the same two commands, once under
    Wayland and once under X11 (`WAYLAND_DISPLAY= cargo run …` forces X11).
  - Windows 11: the same two commands from a Developer Command Prompt (for `fxc.exe` and `rc.exe`). RSS comes from
    `ps`, which Windows lacks, so read it from Task Manager there.
- Screen readers on each OS; the ⌘K palette, menus and multiple windows on Linux and Windows.
- Issues for M7: text input, selectable text, the GPUI source (R-O3) and `gpui-component` (R-O4), the Metal
  Toolchain in the build, video replay (R-O8).
