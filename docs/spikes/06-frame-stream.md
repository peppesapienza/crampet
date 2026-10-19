# Spike #134 — Frames streamed by CrampetDriver

Date: 2026-10-19 · Xcode 27.0 · iPhone 17 simulator ("Crampet frame-stream spike", its own device), iOS 27.0 ·
fixture app with `-crampetSkipLogin -crampetDisableAnimations`.
Reproduce with `spikes/06-frame-stream/run.sh`: phases A–E by default, and `SPIKE_PHASES=FG` for the soak
(`SPIKE_ROUNDS`, `SPIKE_BASELINE_ROUNDS`, `SPIKE_SOAK_MINUTES`). The report is in `.build/spike-06/report.md`, written
after each phase, and the sample frames are in `.build/spike-06/frames/`. The driver side isn't in main: it's
`spikes/06-frame-stream/driver-route.patch` (`FrameSpike.swift` and one route in the driver), which `run.sh` applies
for the run and takes out after.

**Read the absolute times with care.** Other agents were building and running simulator tests on the same Mac
throughout, at a load average of 250–330. Tap times are ~10–20% above S1's. Comparisons within one run hold, and the
two full runs agree on everything below except where noted.

## Question
Can CrampetDriver serve frames fast enough for the app's live mirror (D62), without slowing the deterministic path
(`snapshot`, `act`)? The fallback is ScreenCaptureKit on the Simulator window.

## What was built
`POST /v1/spike/frame` (outside `DriverRouter`, unauthenticated, spike only) answers one JPEG. Headers choose the
scale (of the screen's pixels), the JPEG quality and where the capture runs:
- `main`: `XCUIScreen.main.screenshot()` on the main actor, the only way Swift allows (`XCUI_SWIFT_MAIN_ACTOR`);
- `background`: the same public selectors called from a detached task through the Objective-C runtime, which the
  annotation forbids;
- `private`: WebDriverAgent's `screenshotDataForQuality:rect:error:`, for comparison only.

Scaling and JPEG encoding run off the main thread. The host polled with one or more requests in flight.

## Results

**A. Capture cost.** 40 frames back to back per row; the two runs agree within a few ms.

| Capture | Output | KB/frame | Capture p50 | Encode p50 | Round trip p50 | fps |
|---|---|---|---|---|---|---|
| main | 1.0× 1206×2622, q0.6 | 87 | 97 ms | 26 ms | 126 ms | 7.9 |
| main | 0.5× 603×1311, q0.6 | 28 | 97 ms | 25 ms | 126 ms | 7.8 |
| main | 0.33× 397×865, q0.5 | 12 | 97 ms | 24 ms | 123 ms | 8.0 |
| background | 0.5×, q0.6 | 28 | 106 ms | 25 ms | 133 ms | 7.3 |
| background, 2 or 3 in flight | 0.5×, q0.6 | 28 | | | | 9.5 |
| main, 2 in flight | 0.5×, q0.6 | 28 | | | | 9.5 |

- **The capture is ~100 ms whatever the output size.** XCTest asks testmanagerd for a full-resolution PNG; scaling
  only saves encoding and bandwidth. With requests overlapping, captures serialise: **the ceiling is ~10 fps.**
- Today's `/v1/screenshot` (full PNG, base64 in JSON) takes ~100–105 ms per round trip, so it isn't slower to capture,
  only heavier to carry.
- 0.33× is readable at inspector size, and 0.5× is sharp in a focus view (`frames/A-*.jpg`). At ~8 fps, 0.5× is
  ~0.2 MB/s and 0.33× ~0.1 MB/s on loopback.
- `private`: Xcode 27's XCUIScreen doesn't answer `screenshotDataForQuality:rect:error:` (every request failed), so
  WebDriverAgent's route is gone. Dropped.

**B. Cost to snapshot and act.** 12 cycles of snapshot, tap "Show details", tap `details.close`, snapshot, with
frames polled as fast as they come, one request in flight.

| Stream | Stream fps during the cycles | snapshot p50 / p90 | act p50 / p90 | Errors |
|---|---|---|---|---|
| none (run 1 / run 2) | – | 53 / 59 · 65 / 96 ms | 452 / 495 · 502 / 576 ms | 0 |
| main 0.5×, unthrottled | 2.9 · 2.6 | 148 / 177 · 177 / 208 ms | 560 / 600 · 592 / 697 ms | 0 |
| main 0.5×, capped at 10 fps | 2.8 · 3.0 | 154 / 190 · 149 / 168 ms | 567 / 629 · 551 / 564 ms | 0 |
| main 0.33×, capped at 5 fps | 2.3 · 2.2 | 144 / 156 · 145 / 164 ms | 544 / 563 · 558 / 630 ms | 0 |
| background 0.5×, unthrottled | 6.6 · 3.6 | 52 / 55 · 59 / 123 ms | 445 / 483 · 617 / 1407 ms | 0 |

- **Capturing on the main actor competes with every command.** `snapshot` takes ~3× as long, and `act` ~100 ms more.
  The stream itself drops to 2–3 fps while commands run, because both queue for the main thread. Capping the rate
  doesn't help much: one capture blocks the main thread for ~100 ms whenever it runs.
- **Run 2 had one hang.** In phase C with a main-actor stream, an `act` never returned and the host gave up after
  60 s. It didn't recur in run 1 or run 3. Treat it as a real risk of main-thread capture until it's explained.
- **Capturing off the main thread left `snapshot` and `act` unchanged in run 1** (52 vs 53 ms, 445 vs 452 ms), with
  frames still at 6.6 fps during the taps. Run 2, under heavier load, shows a worse `act` p90 (1.4 s) and only 3.6
  fps. That's not conclusive either way; it needs a soak on a quiet machine.

**C. From a tap to the frame that shows it.** 8 taps on "Show details" (the sheet slides up), measured from sending
the tap to the arrival of the first frame that differs from the frame before it.

| Stream | Tap acknowledged, p50 | First changed frame, p50 / max |
|---|---|---|
| main 0.5× (run 1 / run 3) | 610 · 693 ms | 639 / 1063 · 732 / 875 ms |
| background 0.5× | 457 · 471 ms | 461 / 555 · 445 / 557 ms |

With an off-main stream, the mirror shows a tap's effect about when the `act` returns, and the `act` itself is
XCTest waiting for the app to settle (S1). The mirror is as fresh as the driver's own view of the app. 7 of 8 taps
were detected; the eighth landed between frames that looked alike.

**D. CPU of the driver's runner process** (`top`, 3 s; run 3). Idle 0%. Main-actor stream at ~7.5 fps: 21–23%.
Off-main at ~6 fps: 17%. This counts only the runner; the screenshot work in testmanagerd and the simulator's
render server isn't included.

**E. What the stream shows** (`frames/E-*.jpg`, run 3). A sheet, the software keyboard (its Passwords bar
included) and SpringBoard after the app is terminated all come through. A relaunch streamed 23 frames in 3 s with no
failed request. A request cancelled mid-flight left nothing behind: the next one answered in ~200 ms.

**Not measured: ScreenCaptureKit on the Simulator window** (the fallback). The measuring process needs the Screen
Recording permission, which this environment can't grant. Measure it only if the off-main capture doesn't hold.

## Soak (same day, after rebasing onto main's driver fixes)
The soak the first conclusion asked for, with off-main capture (background, 0.5×, q0.6, one request in flight,
unthrottled). The Mac was still shared with other agents' builds and tests.

**F. The fixture's flows with a stream running.** The 6 flows per round ran through `Runner`, as
`FixtureFlowsE2ETests` runs them, on the same driver that served the frames:
- 3 rounds without a stream: 3/3 green;
- **20 rounds with a stream: 20/20 green, 120/120 flow runs, 0 failures.**

**G. The stream on its own.** Stopped by the owner at 25 of 30 minutes. The harness then wrote its report only at the
end, so the per-flow durations, the stream's rate during F, round-trip percentiles, `health` and the runner's
memory were lost; it now writes the report after each phase. From the progress log:

| Minutes | Frames | fps | Failed |
|---|---|---|---|
| 0–5 | 2,096 | 7.0 | 0 |
| 5–10 | 2,111 | 7.0 | 0 |
| 10–15 | 2,104 | 7.0 | 0 |
| 15–20 | 2,104 | 7.0 | 0 |
| 20–25 | 2,118 | 7.1 | 0 |

10,533 frames in 25 minutes, none failed, at a rate that didn't drift. A leak that grew the capture's cost or stalled
the runner would have shown as a falling rate. Memory itself wasn't measured.

## Conclusion
**Go for driver frames, captured off the main thread** (owner, 2026-10-19). Built in #141 (the driver command),
#142 (the `ScreenFrames` port) and #143 (the app's mirror).
1. **Capture off the main thread.**
   - On the main actor, frames make every command slower (B) and once stalled an `act` for 60 s.
   - Off the main thread, they cost the commands nothing in the clean run, and the soak passed: the flows 20/20
     green with a stream running, and 25 minutes of streaming with no failure and no slowdown.
   - The path calls public XCTest selectors against their main-actor annotation, through the Objective-C runtime.
     That's legal API, but Apple doesn't promise it works, so the real command keeps a fallback behind a flag: a
     main-actor capture at ≤ 2 fps that pauses while a command runs.
   - Recheck it with each new Xcode, and measure the runner's memory over a long stream when the command is built.
2. **Expect ~8 fps, not 30.** The capture is ~100 ms per frame and doesn't overlap, so ~10 fps is the ceiling. That's
   enough to follow a run or an agent, and a tap shows up as soon as its `act` returns. Smooth playback is the
   recording's job: `simctl io recordVideo` (#135) feeds replay at the simulator's own frame rate.

## Proposed shape, if it's a go
- **Driver:** `POST /v1/screen/frame` returns one JPEG (`scale`, `quality` in the payload), binary rather than JSON
  and base64. `DriverRouter` gets a route kind for a raw body, and `health.supportedCommands` lists it. Polling, not
  `multipart/x-mixed-replace`:
  - the capture costs ~100 ms per frame, so a request per frame costs nothing extra on loopback;
  - `HTTPServer` sends whole responses today, so a stream would need streamed bodies;
  - a poll can be cancelled cleanly (E).
- **Host:** a `ScreenFrames` port in `Device` (an `AsyncSequence` of frames at a target rate), implemented in
  `DeviceIOS` with two requests in flight. It runs only while a view shows it and stops with the session.
- **App:** the inspector and the focus view draw the latest frame. They default to 0.5× at 8 fps, or 0.33× when
  the mirror is small.
- **Docs:** 08-interfaces §1 (the command) and 05-device-layer (the port). An ADR only if the driver's contract
  changes beyond adding a command.
