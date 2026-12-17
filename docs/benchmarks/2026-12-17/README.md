# Simulators without some system services, 2026-12-17

What turning iOS's background services off (D84, #249) does to a run. Crampet 3c015b3 (release), the one-step flow
(`bench.one-step`), iPhone 17 on iOS 27.2, an 8-core Mac with 16 GB on macOS 27.0.1. Only Crampet was measured.

Three cases took turns for 6 rounds, each on a new simulator: every service on, a short list of 53 launchd jobs off
(widgets, Siri, Screen Time, News and Weather, analytics), and all 173 of simslim 0.17.0's off. Each simulator had a run
on its first boot, one once the Mac was idle again, and one after a reboot. All 54 runs passed, and launchd confirmed
each list as off.

| Median of 6 | Every service on | 53 off | **173 off** |
|---|---|---|---|
| Run on the simulator's first boot | 93.3 s | 64.6 s | **52.8 s** |
| Run on a later boot | 45.1 s | 33.5 s | **26.2 s** |
| Of it, the driver's start | 32.1 s | 21.0 s | **16.0 s** |
| Run once the Mac was idle (see below) | 17.4 s | 12.1 s | 11.2 s |
| Load average after a run on a later boot | 177 | 53 | **13** |
| The simulator's processes, idle | 307 | 213 | **92** |
| The simulator's memory, idle | 3.1 GB | 1.9 GB | **0.8 GB** |

- **The gain is after a boot.** A run there is 19 s faster with everything off, 41 s on a simulator's first boot.
- **It isn't shown for a simulator that's been up for long.** "Idle" is a load average under 4, 8 to 21 minutes after the
  boot with every service on and 2 to 3 minutes with 173 off. The same flow took 11.2 s the day before on a simulator
  that had been up longer ([2026-12-16b](../2026-12-16b/README.md)), as fast as with the services off.
- **No evidence it fixes #379**, the test that fails after a cold boot: from cold, taking turns, it passed 4 of 4 times
  with every service on and 4 of 4 with all off.
- **10 rounds were planned**; it stopped at 6, the cases being much further apart than the runs of each.
- Two of the owner's simulators were booted and idle throughout, the same for each case. The Mac slept during one wait,
  never during a run.

`raw/services.ndjson` has a row per run and one per idle simulator (`settled-state`). Memory is `top`'s, summed over the
simulator's processes.
