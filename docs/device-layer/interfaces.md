# 05 — Device layer: Interfaces

Part of [05 — Device layer](../05-device-layer.md); read that first for the context.

## 1. Interfaces

The ports and types live in `crates/device`, whose doc comments are the reference:
- `DeviceLifecycle` (`src/lifecycle/mod.rs`) controls a device outside the app's UI: find, boot, prepare, install,
  launch, permissions, and the evidence a run collects. iOS: `SimctlLifecycle`.
- `UiDriver` (`src/interaction/driver.rs`) acts inside the app: snapshots, element actions (§1.1), raw swipes,
  alerts, buttons, the keyboard and screen frames (§1.3). `HttpUiDriver` (`driver-client`) implements it over the
  driver's HTTP API.
- `DriverLauncher` (`src/interaction/launcher.rs`) builds the platform's driver and starts it on a device, which is how
  a run gets its `UiDriver` (#13). iOS: `XcuiTestDriverLauncher`.
- `DeviceSession` (`src/session/mod.rs`) is what the rest of Crampet uses: session refs, identity queries, actions
  with an effect check, waits. `ScreenFrames` (`src/screen_frames.rs`) feeds the live mirror (§1.3).
- `SelectorMatcher` is in `execution`, not `device`, because selectors are a `flows` concept. The `Runner` composes it
  with the session: `waitFor` waits until the selector matches one element, `scrollUntilVisible` scrolls and matches,
  bounded by `maxScrolls`.

Choosing and booting a device:
- **Selection.** A `DeviceSpec` with an id takes that device exactly. Otherwise it takes the available devices of its
  model (and OS version, if given), preferring one already booted, then the newest OS, then the smallest id, so the
  choice is stable. A project's pin (D49) is chosen differently: the model's, or the newest iPhone's, newest OS,
  ignoring what's booted.
- **OS versions** match on the components they name: `27.1` satisfies `27`; `27` and `27.0.1` satisfy `27.0`; `27.1`
  doesn't.
- **Booting** creates a device of the model when none matches (D66) and pins the spec's locale (D29), rebooting when
  that changes it. The devices it created are what `crampet doctor --clean` deletes.
- **One session per device** (#371). `boot` claims the device before it changes anything on it, and the claim goes
  with the driver until that has stopped. A device another session has, in this process or another, is refused at
  once with `DEVICE_UNAVAILABLE`, unless that session is already ending: then `boot` waits for it. If only a kept driver
  is there (below), `boot` asks its process for the device and waits up to 10 s.
- <a id="a-driver-kept-between-runs"></a>**A driver kept between runs**
  ([ADR-0019](../adr/0019-keep-the-driver-between-runs.md)). `engine`'s `KeptDrivers` holds it, with its claim, after
  a run that may keep it has completed. `boot` asks its `HeldDevices` for the device it picked: a session that may use
  the driver, in the same locale, gets driver and claim if it answers `health` within 2 s. Any other session in this
  process stops it and claims the device anew. Its output goes to each run's own `driver.log`; what it writes in
  between is dropped. A line can come late, so a run gets the driver only if it hides every secret of the runs
  before (`SeenSecrets` compares hashes: the values are let go of when each run ends). It's stopped after 10 idle minutes or 50 uses, when
  its project is let go of (its window closed, the app's setting turned off), or when another process asks for the
  device, which the claim says (`DeviceClaim::is_wanted`, looked at twice a second).
- **Between commands** ([ADR-0020](../adr/0020-a-background-service-for-the-driver.md)) the same `KeptDrivers` runs in
  a process of its own, `engine`'s `background` module. A command's `HeldDevices` asks it for the device over a
  connection that stays open, the lease: the service claims the device, starts or reuses the driver, and gives its
  address, which `DriverLauncher::connect` drives directly. A connection that closes without a release stops the
  driver. No service, or none that can have the device: the command claims it and starts its own driver.
- A crash report appears a few seconds after the crash, so the lifecycle waits for it as long as the platform takes
  (iOS: 8 s) rather than reading too early.

Not on the ports: animations. The app under test turns them off with a launch argument (`-crampetDisableAnimations`,
D4), since XCTest has no public API to do it from outside the app. A driver whose platform can't do something (a
hardware back button on iOS, screen frames in a fake) answers `UNSUPPORTED`.

Design rules:
- **The host decides *which* element; the driver re-finds it and acts on it in a single request.**
  - Host: normalisation (the platform's adapter), ref allocation and waits (`DeviceSession`), selector matching
    (ranking, relational selectors, fallbacks, ambiguity) and scroll-until-visible (`SelectorMatcher` + `Runner` in
    `execution`). This logic is unit-tested with recorded snapshots and is reused for Android.
  - Driver: snapshots, plus acting on an element identified by an exact-match `ElementQuery` at action time.
- **Flows and actions are identity-based, never coordinate-based.** Coordinates from an earlier snapshot are never sent
  to the driver. The only coordinate inputs are explicit `point` selectors (grade F, flagged) and raw `swipe` gestures.
- Refs (`e12`) belong to the session (`SessionRefs`, D10). An element keeps its ref from one screen to the next while
  it's unmistakably the same: its identity query is unique without an index, and its centre is within 24 pt (the
  driver's `TARGET_MOVED` tolerance) of where it was. Anything else gets a new number, and numbers are never reused.
  So agents can batch actions on untouched elements, while a ref whose element changed or left is stale: an error the
  agent recovers from with the screen it was just given, or `observe`.
- Waits poll `snapshot` (every 100 ms, never past the deadline) until the condition holds or the timeout expires.
  There are no sleeps. The interval doesn't back off: a snapshot takes 50–110 ms, and doubling the interval to 1 s
  made a wait end up to a second after its condition held.
- A step that follows an action within 300 ms can find its element on the screen that action settled on
  (`Committed::recent`) instead of a new snapshot. Only a match counts: an absence is always read off a new
  snapshot, and when the driver refuses the action because the screen moved on, the runner finds the element again on
  a new one. A launch makes the latest snapshot old at once.
- Waiting for a launched app to reach the foreground also takes one snapshot and discards it, within the same
  timeout; only a missing driver fails the wait. A new iOS process
  answers it only after loading its accessibility bundles (about 3 s), so the next step's time and timeout don't
  include that ([ios §3](ios.md#known-hard-problems-budget-for-them-agent-devices-runner-is-proof-they-exist)).
- `scroll` is a raw swipe through the middle of an area, from 70% to 30% of the way across it: a named container, else
  the largest scroll view on screen (one running the way of the scroll first), else the screen. Nothing is aimed at a
  point from the snapshot. The content coasts on after the swipe (~2 s on the fixture's list), and the session settles
  before returning, so a scroll takes ~3.1 s there. A slower drag (below ~350 pt/s) doesn't coast and takes 1.9 s, but
  moves half as far, so it takes more time to get anywhere (measured, #359). A scroll that changes nothing means the
  content is at that end. An agent's scroll says so once the screen has equalled the one before for 0.6 s, not after the
  whole settle timeout (2.2 s at the end of the fixture's list, 4.1 s before), and scrolls again if it doubts it. A
  run's `scrollUntilVisible` keeps the whole timeout (`scroll_patiently`): an unchanged scroll fails its step, and a list
  that fetches its next page in 1–3 s at its end must not.
- `DeviceSession` runs one call at a time, first come first served: every call waits for
  the previous one to finish, settling and waits included, so concurrent requests (an MCP client running a batch in parallel,
  a UI preview observing during an action) can't interleave snapshots or ref numbering. A queued action resolves its
  ref against the screen at its turn, and a cancelled waiting call leaves the queue without running.

### 1.1 How an action reaches an element

Tapping coordinates taken from a snapshot is unsafe. Between snapshot and tap:
- the layout can shift, or animations and the keyboard can move things;
- the element can become covered by a toast or sheet;
- the element can be off-screen.

Any of these can make a tap "succeed" on the **wrong element**, the worst possible failure for a self-healing tool.
So every element action goes through these steps:

1. **Build the identity query (host).** From the chosen `ElementNode`:
   - use `identifier` when present (with the label if the identifier alone is shared);
   - otherwise use the native type + label, or the native type + text;
   - add `index` only when the snapshot has several identical matches (`Snapshot::query` counts them as the
     driver will);
   - a query needs at least one identity key (identifier, label or text): role and index only narrow, and the driver
     answers `INVALID_ARGS` to a query without one;
   - attach the expected frame.
2. **Resolve at action time (driver).** The driver runs an `XCUIElementQuery` for that identity and requires exactly one
   match (or the given index). Then:
   - scroll into view if needed: a target under the screen's top or bottom bars, or off screen, is dragged clear
     (D63);
   - check it is hittable;
   - act on the element itself: `element.tap()`, `element.typeText()` (which also handles focus), and so on.
3. **Fallback, still identity-based.** If the XCUIElement API can't act, the driver taps the centre of the frame it
   **just resolved** in step 2 and reports `method: coordinateAtResolvedFrame`. Two cases trigger this:
   - XCTest's wait-for-idle stalls (apps with constant animation);
   - `isHittable` misreports (a known SwiftUI quirk).

   The fallback rate is tracked per project; a high rate is a diagnostic signal.
4. **Refuse rather than guess.** No match, several matches, or a resolved frame far from `expectedFrame` returns
   `TARGET_NOT_FOUND` / `TARGET_AMBIGUOUS` / `TARGET_MOVED`. Then:
   - the runner re-snapshots and retries within the step's timeout (and once past it, when the element came from the
     reused settled screen);
   - the agent gets a tool error and calls `observe` again.
5. **Verify the effect (host).** After an action, `DeviceSession` polls until the screen differs from the one before
   and two snapshots in a row agree (or ~3 s pass), and reports `changed` with the settled screen. Two actions whose
   answer is known to be quick or known already end sooner when the screen stays as it was: an agent's scroll after
   0.6 s, and typing the text a field already shows after 0.75 s (the driver has waited for the keyboard by then). Any change
   restarts that. Taps and the other actions wait the whole timeout, as an app can answer a tap by a network call
   seconds later (#359). The agent's tools
   return that screen (D9). Polls are 100 ms apart. The first is taken without system surfaces, as it can't be the
   settled screen; every later one has them, so the settled screen always does. The second agrees with the first on
   the app's tree alone, which is enough only while the system surfaces are as they were before the action: when they
   changed, a third snapshot confirms them. For flows (M1): if nothing changed, record a `noEffect` warning, visible in results and an
   input to triage.
   - **The runner doesn't wait for a quiet screen** (#245). Its actions end on the first snapshot, system surfaces
     included, that differs from the one before (or at the timeout), and commit it as not settled. Instead, a step that
     finds an element, to act on it or to assert it's there, needs it stable: the same element matched at the same frame
     on two snapshots in a row. A not-settled snapshot can be the first sighting while it's recent, never the confirmation; a
     settled one (from a wait, an observe or an agent's action) that's recent is enough alone. A target that never
     holds still within the timeout fails the step (`TARGET_NOT_FOUND`) without being acted on. An absence or a text
     check must hold on two new snapshots in a row, and a step that reads one screen (a scroll, a `point` tap, the
     focused field) waits for it to be quiet first, up to 3 s (#264). This keeps a tap, and a passing assertion, off
     the outgoing screen during a transition; only those few steps pay for a screen that never goes quiet.
     Scrolls compare screens to find the end of the content, so they and every agent tool keep waiting for quiet.
   - For input (taps, typing) a change is in what the screen shows: elements and their attributes, and whether a
     keyboard shows. Frames and the keyboard's keys don't count, so a layout that only moves isn't an effect. A
     keyboard coming back from minimized lifts the whole form, and a tap the app ignored meanwhile passed with no
     warning (#149).
   - For scrolls, alerts and `hideKeyboard`, anything counts: a scroll only moves things.

Android uses the same pattern: UiAutomator `By.res()` / `By.desc()` / `By.text()` → `UiObject2.click()`.

### 1.2 Element fingerprints

An `ElementFingerprint` records what an element is and where it sits, in selector vocabulary. `InteractionTrace` keeps
one for the target of every tool call, with the screen it was on (D69), and synthesis picks selectors from it
([06 §1](../06-agents.md#1-roles)).
`Snapshot::fingerprint` builds one (`None` for a ref that isn't in the snapshot). `DeviceSession::fingerprint`
does the same against the latest screen, with `element`'s stale-ref errors; it also accepts system surfaces,
because describing an element isn't acting on it.

The type is `ElementFingerprint` (`crates/device/src/elements/fingerprint.rs`): the element's role, identity
strings, frame in points as captured, whether it's on a system surface, and its ancestry, nearest first.


What's in it and why (D33):
- **The same element on an unchanged screen gives an equal fingerprint.** It holds only what describes the element on
  screen: no ref, generation or time. It also leaves out what changes between two snapshots of one screen (traits:
  focus, selection) and what a selector can't name (`nativeType`, `placeholder`).
- **Look-alikes differ.** Ancestry tells apart the "Edit" button of each card, and the frame tells apart two rows with
  the same text in one list. Every ancestor is kept, unnamed containers too, so nothing is lost before synthesis
  chooses an anchor. An element nested in its twin (D21) is that twin: both refs give the outer one's fingerprint, as
  `SelectorMatcher` counts it.
- **Equality is exact.** The frame isn't bucketed, so a scroll or the keyboard makes a new fingerprint. A grid would
  flip elements that sit on a bucket edge and would lose the position a `point` selector needs. Whether an element
  that moved is still "the same" is up to the consumer, as `SessionRefs` decides with its 24 pt drift.
- **No hash** (D23). The value is stored as it is and compared field by field.
- **No ambiguity counts.** Device would count exact matches, but selectors normalise strings (D16) and count a twin
  once (D21). So synthesis checks a candidate selector's uniqueness against the trace's snapshot with selector
  semantics, rather than trusting a count from Device.
- **Stored in the recording, not pointed at.** A trace entry could name its target as `(snapshot, ref)` instead, since
  the snapshot is kept anyway. But a recording should read on its own (an event log, a CI artifact, the review UI)
  without loading a snapshot per action, and a fingerprint costs a few hundred bytes next to tens of KB per snapshot.
- Strings are the snapshot's. Fingerprint a snapshot from `redactingSecrets` when a secret may have been typed
  (boundary 7). The session doesn't know the secrets, so `agent-tools` redacts, with the tool session's
  `SecretScope`.

### 1.3 Screen frames

`ScreenFrames` gives the app's live mirror (D62) a device's screen without the app knowing the driver (boundary 2).
It is a stream of JPEG frames in `device`, over any `UiDriver`, so the rate logic is written once and an Android
driver only has to implement `screen_frame`. A driver that can't answers `UNSUPPORTED`, the trait's default, so fakes
needn't implement it.

- **Pull to start, drop to stop.** Iterating starts the polling; leaving the loop, cancelling the consuming task or
  dropping the iterator stops it, and nothing is captured before or after. Each iteration is its own stream.
- **Rate and scale.** `rate` is the most frames a second and `scale` is of the screen's pixels, in (0, 1]; anything
  else is `INVALID_ARGS`, not a stream of frames the driver refuses. A capture takes ~100 ms whatever the scale (spike
  \#134), so ~10 fps is the ceiling.
- **Two requests in flight.** Two pollers each start a request every two periods, staggered by one, so together they
  start `rate` a second and a capture longer than that sets the pace. Two in flight give ~9.5 fps against ~7.5 with
  one, because the second hides the round trip. The pollers don't go through `DeviceSession`'s turns: a frame never
  waits for a snapshot, and the driver captures off the main thread, so it never delays one either.
- **Newest wins.** The stream buffers one frame, so a slow consumer sees the latest rather than a queue, and a frame
  captured before one already handed out (the slower of the two requests) is dropped: frames arrive in capture order.
- **A device that comes later.** The stream takes a closure that is awaited when iteration starts; `None` ends it.
  It is asked again when the driver turns out to be gone, and `None` then means the driver went away on purpose,
  so the stream ends without an error: that is how `Engine::screen_frames` follows a run session, whose driver may not
  be up yet and stops with the session. Another driver in its answer is polled instead; `awaiting_replacement` waits
  for one, for a run that starts its driver again (D86).
- **One capture for two readers.** A session records its screen ([08 §3.1](../08-interfaces.md#31-the-frame-track))
  with `capture`, one frame outside any polling. While a mirror polls, `tapped` hands its frames to the recorder,
  which then takes no periodic ones of its own, so the two don't share the ~10 captures a second.
- **A failed frame is skipped** (a timeout, an XCTest exception, a mismatched answer); the poller asks again at its
  next turn. The stream ends only when the consumer stops or the driver is gone: `DRIVER_UNAVAILABLE` five requests in
  a row ends it, throwing that error unless another driver takes its place, while one refused connection under load is
  skipped like any other failure.

`HttpUiDriver::screen_frame` is `POST /v1/screen/frame` with the default quality and an `offMain` capture,
timing out after 5 s. A run session's frames come through `Engine::screen_frames`
([08 §3](../08-interfaces.md#3-engine-public-api)).
