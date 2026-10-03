# 0004 — Crampet interprets flows itself; host matches, driver acts by identity
Status: Proposed · Date: 2026-09-26

## Context
Flows must run deterministically, with per-step evidence, selector fallbacks, and live handoff to the healer on
failure. With our own driver (ADR-0002) there is no external replay engine to delegate to. We still have to decide
where selector resolution happens.

## Decision
- The `Runner` in the Execution context interprets the Flow IR step by step through `DeviceSession`.
- Selector matching (ranking, relational selectors, fallbacks, ambiguity), waits (snapshot polling) and
  scroll-until-visible run **on the host** (`SelectorMatcher`, in the Execution context) against normalised `ElementNode` snapshots.
- Actions are **identity-based**. The host sends an exact-match `ElementQuery` (identifier, or role+label/text+index)
  with the expected frame. The driver re-resolves it at action time and acts on the element itself via the XCUIElement API.
  A coordinate tap is used only at the **just re-resolved** frame when the element API can't act; that fallback is
  reported. The driver refuses (`TARGET_NOT_FOUND`/`AMBIGUOUS`/`MOVED`) rather than guessing.
  Coordinates from an earlier snapshot are never used. See 05-device-layer §1.1.
- The host verifies the effect after actions (`noEffect` warning).
- On failure the device session stays alive for the healer.

## Why
- **Live handoff**: the healer starts exactly where the flow failed.
- One matching implementation is shared by the runner, authoring verification, heal verification and future Android,
  and it can be unit-tested with recorded snapshots and no simulator.
- The driver stays small, which matters because it must be reimplemented for Android. Its only matching is the exact
  identity query, which maps directly to UiAutomator's `By.*` selectors.
- Re-resolving at action time closes the snapshot→tap race (layout shifts, overlays, keyboard), which would otherwise
  produce silent wrong-target taps. For a self-healing tool that is the worst failure mode.

## Alternatives considered
- **Full selector language in the driver** (`XCUIElementQuery` for everything): XCTest's own matching and waiting, but
  slower per query, iOS-only semantics for relational selectors, and logic duplicated per platform.
- **Host resolves, driver taps coordinates** (what Maestro and agent-device ultimately do, mitigated with retries and
  tap-point rules): simplest driver, but leaves a race between snapshot and tap that can hit the wrong element.
- **Compile to another runner** (Maestro, agent-device `.ad`): adds dependencies (ADR-0001) and loses the handoff.

## Consequences
+ Full control over semantics and evidence; per-step results map 1:1 to step ids.
− A snapshot per wait/poll costs time; mitigated by fast `snapshot()` (S1 target < 300 ms) and backoff.
− Retries, timeouts and JUnit are implemented by us (small).

## Validation
- S1: `act(.tap)` under 250 ms with identifier re-resolution; fallback rate under 5% on the fixture.
- M1: fixture flows 20/20 green, including drift variants with an overlay and a layout shift, and zero wrong-target taps.
