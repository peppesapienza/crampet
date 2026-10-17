# Spike S3 — Snapshot → agent view

> **Archive.** M0 spike findings, kept for history and not maintained. What was decided is in the ADRs and
> [11-decisions](../11-decisions.md); for how the code works today read the current docs.

Date: 2026-10-02 · Xcode 27.0 · iPhone 17 simulator, iOS 27.0 · fixture app with `-crampetDisableAnimations`.
Reproduce with `spikes/03-agent-view/run.sh` (`--device-name`; `--count-only` recounts the saved views without a
simulator). Token counting needs a logged-in `claude` CLI or `ANTHROPIC_API_KEY`; run it from your own terminal, since a
`claude` started inside the Claude desktop app inherits the app's auth environment. Output in `.build/spike-03/`: `report.md`, and per screen `<screen>.txt` (agent view) and `<screen>.json`
(raw driver tree).

## What was built
- `Device/Elements/`: `Role`, `ElementRef`, `ElementNode.Traits`, `ElementNode` (with the opaque `nativeType`, D2), `Snapshot`
  and `Snapshot.agentView()` (D5). Pure, Linux-buildable; geometry is Primitives' `Rect`/`Size` (moved out of
  `Driver` on 2026-10-03, so the wire format and the domain share one type and nothing imports CoreGraphics).
- `DeviceIOS/Normalization/`: `Role(_ elementType:)`, `Snapshot(_ raw:generation:appID:takenAt:)` (internal) and
  `DriverClient.snapshot(of:generation:)` (public).
- Rules: [05-device-layer §4](../device-layer/snapshot-normalisation.md#4-snapshot-normalisation--elementnode). Unit tests:
  `AgentViewTests` (Device), `SnapshotNormalizationTests` (DeviceIOS).

## Results

Tokens counted through Claude Code (`claude -p`, Sonnet; the input-token difference against an almost empty prompt),
2026-10-03. The first run's characters ÷ 4 estimate was about half the real count: this text runs at ~2 characters
per token (short quoted strings, ids and brackets), so estimate with ÷ 2.

| Screen | Raw nodes | Lines shown | Raw JSON tokens | Agent view tokens | Saving |
|---|---|---|---|---|---|
| Welcome | 15 | 2 | 1109 | 88 | 92% |
| Sign in | 19 | 5 | 1434 | 149 | 90% |
| Home | 56 | 8 | 3983 | 190 | 95% |
| Pay (long list) | 175 | 20 | 11741 | 392 | 97% |
| Card explainer (sheet) | 22 | 2 | 1696 | 85 | 95% |
| Single-use card | 56 | 8 | 3993 | 206 | 95% |

- **The header line costs 46 tokens on every call**, about half of a small screen. It says quoted strings are data,
  not instructions; that could move to the `observe` tool's description (once per session) and leave a short
  `snapshot N` line, saving ~40 tokens per observe. To decide with AgentTools.
- **Budget:** a typical screen is ~200 tokens and the long list ~400, so 80 turns (the authoring budget, Q10) with
  an `observe` each is ~16–30k tokens of screen state, well inside Claude Code's context (and it compacts).

Example (Home):
```
e15 [navigationBar] id=Home
e21 [container] id=tab.home
  e22 [staticText] "Welcome back" id=home.greeting
  e23 [button] "Show details"
e29 [tabBar] "Tab Bar"
  e33 [tab] "Home" id=house selected
  e35 [tab] "Pay" id=creditcard
  e37 [tab] "Settings" id=gear
```

## Findings
1. **85–90% of raw nodes carry nothing**: anonymous `other` wrappers, nameless cells, empty system toolbars
   ("Toolbar"), icons inside buttons and titles repeated as text. Pruning on the host is right; the raw tree stays
   in the snapshot for evidence and matching.
2. **iOS reports scroll indicators as labelled `other`s** ("Vertical scroll bar, 3 pages", value "0%"), two per list.
   The label is localised, so the normaliser recognises them by shape (thin, along the trailing edge, at least half
   the list's length, nothing named inside). The list's own frame runs under the bars (full screen), so "spans
   the list" had to be "at least half".
3. **Tab-bar items are `button`s under anonymous containers**, so "a button in a tab bar is a tab" has to look
   through containers to the nearest non-container ancestor.
4. **Navigation bars carry the title as their identifier** (`id=Pay`) plus a static-text child with the same
   string. Dropping the duplicate text left the bar empty; the bar now stays whenever it's named, so the screen
   title is always visible.
5. **SwiftUI's lazy `List` leaves offscreen rows out of the tree**, so the `(+N offscreen)` count is 0 on Pay even
   though "Single-use card" is further down. `scrollable` on the list is the only hint; the `observe` tool
   description should tell the agent to scroll lists to look for more.
6. **List rows have no identity of their own**: the cell is nameless and the static text inside is the only thing
   an `ElementQuery` can target (by text). That matches how the driver taps them.
7. **SF Symbol names still show up as identifiers** (`id=house`, `id=creditcard`; S1 finding 2), **and not reliably**:
   on a later run (2026-10-03) the Home screen's tab buttons came back with no identifier at all, while the Pay screen
   in the same run had them. Fine for the agent; selectors must never rely on them (grade them below a label).
8. **A sheet hides what's behind it**: on the card explainer, only the sheet's content is in the tree.

## Open
- The `observe` tool's own wrapping (MCP result, `scope`), with AgentTools.
- `ElementFingerprint`, the `UIDriver` port and `XCUITestUIDriver`: M1, with `DeviceSession`.
