# Benchmark, 2026-12-16, after the first fixes

Crampet 16137e4 against the same versions of Maestro (2.13.0) and agent-device (0.22.4) as
[that morning's run](../2026-12-16/README.md), after #365 (optional recording), #357 (checks mid-journey), #359 (shorter
waits) and #360 (the driver starts while the app builds). Only the start, the actions and the journeys were timed again.
n=10 for the start and the journeys, 30 for an action; every run passed. Machine: [environment.md](environment.md).

| Median | Crampet, morning | **Crampet now** | Maestro now | agent-device now |
|---|---|---|---|---|
| One-step flow | 13.2 s | 11.5 s | 17.1 s | **6.4 s** |
| First screen for an agent | 11.1 s | 9.4 s | 10.6 s | **4.2 s** |
| Tap and check | 0.50 s | **0.50 s** | 1.19 s | 0.59 s |
| `sign-in` | 17.9 s | **16.5 s** | 28.3 s | 18.4 s |
| `details-sheet` | 17.8 s | 16.4 s | 27.2 s | **13.4 s** |
| `delete-card` | 37.6 s | **36.5 s** | 60.7 s | 40.6 s |
| An agent's scroll | 3.1 s | 3.1 s | – | **1.7 s** |

- **Every journey is 1.1–1.4 s faster**, which is the start. Measured on its own, old and new builds alternating for 10
  pairs (`raw-startup/`), the one-step flow went from 12.7 s to 11.2 s.
- **agent-device still starts faster, by 5.1 s here.** Its one-step flow took 8.9 s in the morning and 6.4 s now, with
  the same version. The first check after its launch fell from ~2.2 s to ~0.35 s; we don't know why. Its journeys didn't
  get faster. So compare tools within a run, not across the two.
- **`sign-in` is close.** agent-device's runs fall in two groups, ~16.3 s and ~18.5 s, in both runs of the benchmark;
  most were slow this time and most were fast in the morning. Ours took 16.2 to 16.9 s.
- **Authored tests** (#357, measured with the change in [#367](https://github.com/peppesapienza/crampet/pull/367)): 11 of
  11 failed on the app where the checks they were asked for are false, and passed on the good one. It was 1 of 4.

## What's left at the start

A one-step flow spends ~5.5 s before the flow begins and ~4.5 s from there to the end of its first action: the
`clearState` reinstall, the launch and the first snapshot. Next: skip the duplicate install (#360, ~0.4 s), and keep the
driver running between runs (#361).

## Reruns on one driver, that evening

`crampet run --watch` (#374, [ADR-0019](../../adr/0019-keep-the-driver-between-runs.md)) keeps its driver between runs.
Only Crampet was timed, n=10, all passed (`raw-watch/`): a rerun of the one-step flow takes **6.6 s**, a separate
`crampet run` 11.2 s. agent-device's 6.4 s above is the fair comparison for a rerun, as its daemon stays up too, but it
was measured hours earlier. Separate `crampet run` commands are as slow as before.
