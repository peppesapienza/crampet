# 0019 — Keep the driver running between runs, inside the process that started it
Status: Accepted · Date: 2026-12-16

## Context
Every run starts CrampetDriver and stops it. Since #360 the start overlaps the app's build, so on a one-step flow (11.5 s,
[benchmark](../benchmarks/2026-12-16b/README.md)) the driver costs:

| Phase | Now | With a driver already up |
|---|---|---|
| Until the first flow starts | ~5.5 s | ~1.8 s (check the build, install the app) |
| The flow: reinstall for `clearState`, launch, first snapshot | ~4.5 s | the same: it's the app's own start (#248) |
| Stopping the driver | ~1.1 s | 0 |

So a rerun would take about **6.7 s instead of 11.5 s** (estimated from the phases, not measured). Someone rerunning one
flow while writing it pays the difference every time.

Within a run the driver already serves flow after flow, each on a fresh `DeviceSession`. What's new is a driver that
outlives the run. Four facts decide how:

- **Its log holds secrets until Crampet redacts it.** XCTest logs the text it types. `processes` reads the driver's output
  through a pipe and writes `driver.log` with the run's secrets hidden (D43, boundary 7). A driver with no Crampet process
  behind it either writes secrets to disk or has no log.
- **Two drivers can't share a simulator.** Starting a second one makes it fail and kills the first (2 of 2 tries, #371).
- **A driver whose Crampet was killed stays up**, and broke 2 of the next 3 runs (#371).
- **Changing the simulator's locale reboots it**, which ends any driver on it.

And one says it can work: a driver left alone for 25 minutes answered its next snapshot in 0.9 s, then served the app's
reinstall and relaunch (one try, iOS 27.2).

## Decision
**A process that stays open may keep its driver for its next run. Nothing runs in the background after Crampet exits.**

### Who keeps one
- **The app**, between the runs it starts, when "Keep the simulator ready between runs" is on in Settings. It's a machine
  setting (`settings.json`), off until the checks under Validation held, and on by default since (2026-12-16).
- **`crampet run --watch`**, a new option: run the selected flows, wait, and run them again when a flow file or
  `crampet.yaml` changes, or on Enter (for a change in the app's code). Ctrl-C ends it. Each rerun is a run session of its
  own, with its own folder. `--watch` with `--ci` or `--junit` is a usage error.
- **Nobody else.** A plain `crampet run`, anything with `--ci`, authoring and `crampet device` start and stop their own.

It watches by looking at the files' modification times once a second, only while it waits: D45 rejected a file-watching
dependency, and this needs none.

### Where it lives
`engine` owns the policy and at most one kept driver per simulator (`KeptDrivers`, state behind a lock, as any stateful
service). `RunRequest` says whether the run may keep its driver. The `device` ports gain what the policy needs and no iOS
detail: a `LaunchedDriver` can say whether it still answers, and can be handed to another session with that session's log
and redaction. `device-ios` implements both.

### When one is used again
When the run's boot has picked the simulator, and only if all of these hold; otherwise it's stopped and a fresh one
starts, as now:
- it's on the same simulator, in the same locale, and was started from the same driver build (the `.xctestrun` path, which holds the sources'
  hash);
- its process is up, and it answers `health` within 2 s;
- the run that used it before ended `completed`, whether its flows passed or failed. After a cancel or an error the driver
  may still be in the middle of something, so it's stopped. A run that failed before its first flow (a compile error,
  usually) never used it, so it's kept.

A kept driver that fails its check costs those 2 s, its stop and a normal start. Once the first flow has begun, a driver that dies
fails the run, as now: retrying would hide a real problem.

### When it's stopped
- After 10 minutes without a run, or after 50 runs, whichever is first. Both are working assumptions.
- When the app quits, the project's window closes, the setting is turned off, or `--watch` ends.
- When another Crampet needs the simulator (below).

### One driver per simulator
This part is worth having without the rest, and comes first (#371). A driver's owner holds an exclusive lock on a file
named for the simulator, in one place on the machine whatever `CRAMPET_STORE` says, from before the start until the driver
has stopped. `boot` takes it before it changes anything on the simulator, as a second run's install alone would already
disturb the first.
- **Held by a run in progress:** the second one fails at once, saying the simulator is in use.
- **Held by an idle kept driver:** the newcomer leaves a request file beside the lock. The holder looks for it twice a
  second, stops its driver and lets go (~1.5 s). The newcomer waits up to 10 s.
- **Free, with a driver still running on it:** its owner was killed. That `xcodebuild` is found by its arguments and
  stopped first.

### Logs and secrets
Each run's `driver.log` starts when it takes the driver and ends when it lets go. Output in between is read and dropped.
A line can arrive late, so a run's log hides its own secrets **and** those of every run that driver served before.
Amended by [ADR-0020](0020-a-background-service-for-the-driver.md) (2026-12-27): the earlier runs' values aren't kept;
a run that doesn't hide them all too gets a new driver.

## Alternatives considered
- **A background service** (accepted since, [ADR-0020](0020-a-background-service-for-the-driver.md)), started by the first `crampet run` and shared by later ones, as agent-device has. It's the only
  option that speeds up separate `crampet run` commands, which is what a script or a coding agent issues, and what the
  benchmark times. It also adds a process the user didn't start: an API and a token between it and the CLI, secrets sent
  across on each run, its own version to match after an upgrade, its own shutdown and crash handling, and a way to find
  `crampet` from the app. Not now. Everything above except its owner would carry over, so it can be added later without
  undoing anything.
- **Leaving `xcodebuild` running on its own**, with its port and token in a file. The least code, but no one is left to
  redact the log, and the Swift driver would need its own idle timeout.
- **Keeping it by default everywhere.** CI wants a clean start, and a plain command that leaves something running
  surprises.
- **Skipping the app's build check or install on a rerun.** Saves up to ~1.8 s more and risks testing an old app.

## Consequences
- Reruns get faster in the app and in `--watch`. **Separate `crampet run` commands don't**, so the benchmark's one-step
  time stays ~11.5 s and agent-device keeps that lead. `--watch` reruns need their own row there.
- A kept driver uses memory while idle: `xcodebuild` and the runner held ~600 MB resident at the start, ~165 MB after 25
  idle minutes, on top of the booted simulator. The 10 minutes bound it.
- A rerun is less isolated than a fresh start: state that builds up in the driver can now cross runs. The E2E soak has to
  cover it.
- The CLI's surface grows by one option (`contracts/baseline`). The driver API `/v1`, the event log and the flow format
  don't change.
- `processes` must be able to switch a running child's log file and redaction.
- Android's driver (M10) gets the policy for free, and needs its own lock and process cleanup.

## Order of work
1. The simulator's lock, "in use" and the clean-up of a leftover driver (#371). It fixes bugs people can hit today.
2. Handing a driver from one run to the next, and `KeptDrivers`, tested on fakes.
3. `crampet run --watch`.
4. The app's setting, and the request file that frees an idle driver.

## Validation
Steps 1 to 3 on 2026-12-16, iOS 27.2: reruns took 6.6 s at the median (n=10). Of 50 runs of the six flows on one driver
all passed, the first ten reruns averaging 99.1 s and the last ten 99.0 s, with the runner's memory falling from 320 to
230 MB. 10 of 10 runs passed after a `SIGKILL` of an idle `--watch`. Neither of two passwords was in either log.

Step 4, the same day: with an idle kept driver, `crampet run` in another process passed 10 of 10 in 13.5 s at the median
(about 2 s of it is the handover), and during a run it was refused in 0.3 s at most. The holder was `--watch`, which
shares all of this with the app; the app's own part is tested on a fake platform. So the setting is on by default.

- A rerun of the one-step flow under `--watch` takes under 7.5 s at the median on the benchmark machine, n=10.
- 50 reruns of the fixture's six flows on one kept driver pass, and the last ten take no longer than the first ten.
- With an idle kept driver in the app, `crampet run` on the same simulator passes, 10 of 10. During a run, it fails within
  a second.
- After `SIGKILL` of a process holding a driver, the next run passes, 10 of 10.
- Two runs with different secrets on one driver: neither `driver.log` holds either secret.
- The app's setting turns on by default only after these hold.
