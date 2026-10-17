# Spike S1 — CrampetDriver

> **Archive.** M0 spike findings, kept for history and not maintained. What was decided is in the ADRs and
> [11-decisions](../11-decisions.md); for how the code works today read the current docs.

Date: 2026-09-28 · Xcode 27.0 · iPhone 17 simulator, iOS 27.0 · fixture app with `-crampetSkipLogin`.
Reproduce with `spikes/01-driver/run.sh` (`--headless`, `--step-delay-ms 1500`, `--device-name`; report at `.build/spike-01/report.md`). Since 2026-09-30 the spike runs on `DeviceIOS` (SimctlLifecycle, DriverBuild, DriverProcess, DriverClient); `run.sh` is now a one-line wrapper.

## Scope of slice 1
Driver: HTTP/1.1 server on `NWListener`, `DriverRouter` (auth, envelope, `commandId` journal, typed handlers),
`health`, `activate`, `appState`, `snapshot`, `act(.tap)` with identity re-resolution, drift check, occlusion-aware
fallback, and `shutdown`. Other commands answer `UNSUPPORTED` (since 2026-09-30: 404 `UNKNOWN_COMMAND`; the
registered ones are listed in `health.supportedCommands`).

## Results vs targets

| Metric | Target (05-device-layer §3) | Measured | |
|---|---|---|---|
| Driver cold start | < 20 s | 12.2 s | ✅ |
| Snapshot (Home, 56 nodes) | < 300 ms | median 52 ms round trip (47 ms in driver); first call 281 ms | ✅ |
| `act(.tap)` round trip | < 250 ms | slice 1: median ~750 ms, tab switch 2.4 s; with animations off (2026-10-02): ~450–600 ms | ❌ accepted (D4) |
| Refusals | refuse, never guess | `TARGET_NOT_FOUND`, `TARGET_MOVED`, `UNSUPPORTED` all correct | ✅ |
| SwiftUI identifiers visible | yes | `tab.home`, `home.greeting` present | ✅ |
| Wrong-target taps (overlay, layout shift) | 0 | 0 (see below) | ✅ |
| Coordinate fallback rate | < 5% | 0 of 100 actions | ✅ |

**Decision: [ADR-0002](../adr/0002-own-xcuitest-driver.md) go** (owner, 2026-10-05). Every target is met except the
tap, whose floor D4 accepts; S5 then ran 15/15 agent runs through the driver.

## Findings
1. **The tap cost is XCTest waiting for the app, not resolution or the tap method** (slice 2 timing split,
   2026-10-01, iPhone 17 / iOS 27.0, per-call timings logged inside the driver):

   | Step | Animations on | Animations off (`UIView.setAnimationsEnabled(false)` in the fixture) |
   |---|---|---|
   | `count` + `exists` + `frame` + `isHittable` | ~70 ms | ~65 ms |
   | `element.tap()` | avg 958 ms (min 665) | avg 333 ms (min 325) |
   | Coordinate tap at the resolved frame | avg 954 ms (min 701) | avg 375 ms (min 359) |
   | Whole `act(.tap)` (median) / tab switch | ~750 ms / 2.4 s | ~410 ms / 390 ms |

   - Both tap paths synthesize the event and then wait for the app to go idle, animations included. The coordinate
     tap is not faster, so the element API stays the default and the coordinate tap stays a fallback.
   - With animations off, about 330 ms per tap remains as XCTest's fixed cost on the public API. The 250 ms target
     is not reachable that way; it needs private event synthesis (`XCSynthesizedEventRecord`, as Maestro does),
     which skips the idle wait and leaves settling to the host's snapshot polling. **Decided (D4, 2026-10-02): no
     private API**; the ~330 ms floor is accepted.
   - Animation time dominates. **Adopted:** an app-side opt-in launch argument (`-crampetDisableAnimations` in the
     fixture) that calls `UIView.setAnimationsEnabled(false)`.
2. **Not every identifier was set by the developer.** SwiftUI exposes SF Symbol names (`house.fill`, `gear`,
   `creditcard.fill`) and some labels (`Home`, `Toolbar`) as `identifier`. Selector grading on the host must not treat
   these as grade A.
3. **75% of nodes are anonymous `other` containers** (42 of 56). Host-side pruning for the agent view is essential,
   and fine to do on the host since the raw snapshot is cheap.
4. **Tab-bar buttons resolve by role + label** (`button` "Pay"), confirming the example-flow change in 04.
5. **HTTP/1.1 + one connection per request is not a bottleneck.** The snapshot round trip is only about 5 ms more
   than the driver-side time.

## Wrong-target tests (2026-10-02)
iPhone 17 / iOS 27.0, animations off, `spikes/01-driver/run.sh --headless`. Target: zero wrong-target taps.

| Test | Fixture | Result |
|---|---|---|
| Overlay: tap "Done" while a toast covers it | Single-use card: the toast (`toast.message`, a sibling drawn over Done) shows 0.5 s after the card, for 3 s, and swallows taps | Refused, `TARGET_NOT_HITTABLE` "covered by staticText id=toast.message" in ~300 ms; the screen didn't change. With a 5 s timeout the same tap waits the toast out, then lands (3.1–3.6 s). ✅ |
| Layout shift: tap "Pay now" while "Decline" keeps taking its place | Settings → Layout shift: every 0.5 s "Decline" is inserted above "Pay now" or removed, so it lands exactly where "Pay now" was; the app counts taps per button | 100 taps, every other one with the frame from a fresh snapshot (as the host will): 83 tapped "Pay now", 17 refused `TARGET_MOVED` (all from the half with an expected frame, i.e. 34% of them), **0 on "Decline"**. Tap median 468 ms, p90 488 ms. ✅ |
| Coordinate fallback rate | All three journeys | 0 of 100 actions: `isHittable` was right every time, so the fallback never fired. ✅ (the fallback path itself is still unexercised) |

- **Overlays: the occlusion check is now "anything else at the centre refuses".** The first version assumed later
  siblings in the tree are drawn on top. SwiftUI orders the tree by position on screen, not z-order: the toast
  starts higher than Done, so it came first, the check picked Done as topmost, and XCTest's `isHittable` agreed.
  The tap "succeeded" and the toast swallowed it. The tree alone can't say which of two overlapping elements is in
  front, and XCTest's hit-test is private API (D4), so the driver now refuses if any other leaf overlaps the
  target's centre, whatever the order. False refusals (a button drawn over a labelled background image) are
  possible; none showed up in the three journeys.
- **Layout shift: re-resolving by identity in the same request is enough.** No tap reached "Decline", even
  without an expected frame: XCTest finds the element, waits for idle and synthesises the touch within ~20 ms, and
  the 0.5 s shift never landed inside that window in 100 tries. The expected-frame drift check is what turns a
  stale snapshot into a refusal instead of a tap; the host must re-snapshot and retry on `TARGET_MOVED`.
- The first tap after a launch is consistently slow (3.4–4 s; `welcome.signIn`, `Settings`): XCTest's first
  query of a freshly launched app. Later taps are ~0.45–0.6 s.
- `simctl launch` returns before XCTest sees the app in the foreground; one run's first snapshot got
  `APP_NOT_RUNNING`. The spike now polls `appState` until `foreground` (4–54 ms); `DeviceSession` must do the
  same after every launch.

## Slice 2 (2026-10-01/02)
- Done: `typeText` / `clear` (focus with `element.tap()`, secure fields, select-all clear with verification),
  `scrollIntoView`, `alert` (system and in-app prompts, settle and same-prompt retry), `swipe`, `pressButton`,
  `screenshot`, `hideKeyboard`; the overlay check before every input; both journeys of the spike pass, including the
  one-time explainer sheet and "Save Password?".
- Objective-C exceptions from XCTest: checked 2026-10-02, none; the catcher was removed. A probe of 16 failing calls (taps, swipes,
  presses and typing on missing elements, typing without focus, off-screen coordinates, activating an unknown
  bundle, acting on a terminated app) raised no exception: XCTest recorded each failure as an issue, which the
  driver intercepts in `record(_:)`. Two calls fail silently, recording nothing: `typeKey("a", modifierFlags:
  .command)` without focus and coordinate taps off-screen, so their effect must be checked (as `clear` does).
- Still open: time-bounding `element.tap()` itself (it can block past `timeoutMs` while XCTest waits for idle), and
  exercising the coordinate fallback, which never fired.

## In-app alerts (2026-10-05)
The fixture's "Delete card?" (a SwiftUI `.alert` on the single-use card screen, S0) on iPhone 17 / iOS 27.0, in
`DeviceIOSE2ETests.driverHandlesTheInAppAlert`:
- **It's part of the app's tree, not a system surface.** The snapshot's `system` is empty. The app's tree holds an
  `alert` node (label "Delete card?") with the title, the message and both buttons, and nothing of the screen
  underneath. So the agent view shows it as ordinary app elements, and `DeviceSession` lets an agent tap "Cancel" by
  ref (`UNSUPPORTED` is only for SpringBoard alerts). The driver's `alert` command finds it only when given the
  `appId`.
- **SwiftUI nests each alert button in another button** with the same label and identifier (`suc.deleteCancel`
  inside `suc.deleteCancel`). XCTest also logs "computed Alert from legacy attributes vs Sheet from modern attribute".
  - The `alert` command listed every button twice, and its tap failed: `alert.buttons["Cancel"]` matched two
    elements (`XCTEST_EXCEPTION`). Fixed: it reads only the outermost buttons, taps the first match, and refuses with
    `TARGET_AMBIGUOUS` if two separate buttons share the label.
  - The agent view shows the inner button as a child line that repeats its parent (`e25 [button] "Cancel"` over
    `e26 [button] "Cancel"`), and the host's query needs an index (`identifier="suc.deleteCancel" index=0`). The tap
    by ref works. Since 2026-10-05 the agent view shows such a twin once (D21).
- Read, cancel (`dismiss` picks "Cancel"), tap by ref, and confirm (`tapButton("Delete")`) all pass. After "Delete"
  the card is gone and "Card deleted" (`suc.deleted`) shows.
