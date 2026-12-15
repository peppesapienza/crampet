# Benchmark, 2026-12-16

Crampet d6ff166 against Maestro 2.13.0 and agent-device 0.22.4, on one iOS simulator with the fixture app. Versions and
machine: [environment.md](environment.md). How to rerun: [../README.md](../README.md). Tracking issue:
[#356](https://github.com/peppesapienza/crampet/issues/356).

## Summary

| Category | Metric | Crampet | Maestro | agent-device | Best |
|---|---|---|---|---|---|
| 1. Start | One-step flow, median | 13.2 s | 17.5 s | **8.9 s** | agent-device |
| 2. Actions | Tap and check the result, median | **0.50 s** | 1.19 s | 0.58 s | Crampet, narrowly |
| 3. Journeys | `sign-in` (short) | 17.9 s | 27.9 s | **16.5 s** | agent-device, narrowly |
| | `details-sheet` (short) | 17.8 s | 26.0 s | **13.3 s** | agent-device |
| | `delete-card` (long) | **37.6 s** | 61.0 s | 40.5 s | Crampet |
| 4. Reliability | Passes, quiet machine | 40/40 | 40/40 | 40/40 | tie |
| 5. Resilience | Drifted journeys still passing, of 18 | 14 | 13 | 14 | tie |
| 6. Resources | CPU of tool and runner, `delete-card` | 30.6 s | 41.8 s | **15.3 s** | agent-device |
| 7. Authoring | Tests that replay | 10/10 | 10/10 | 10/10 | tie |
| | **Tests that catch the bug they were asked to check** | **1/4** | 4/4 | 4/4 | both others |

- **Our worst result is in authoring.** Crampet's authored tests always replay, but usually lack the check the intent
  asked for, so they pass on a broken app ([#357](https://github.com/peppesapienza/crampet/issues/357)).
- **We start slowly and then run fast.** agent-device is ~4.4 s ahead at the start. We make that back on long journeys
  only.
- **Maestro is the slowest** of the three on every journey.

## Read this first

- One machine, shared with other work, and one small app. Differences under ~10% mean little.
- `agent-device` runs the Maestro files through its own engine (`test --maestro`). Its native `.ad` scripts can't pass
  launch arguments, which every journey needs, so this isn't its native path.
- Crampet's times include checking that the app is built (~1.6 s), installing it, and recording the screen. The others
  ran an app that was already installed, and did not record.
- The harness was written by the Crampet project. Where a tool did badly we checked whether the harness was at fault;
  the corrections are listed in [Corrections](#corrections).

## 1. Start

Time for a whole one-step flow (clear state, launch, one check, exit), and for an agent's first readable screen. n=10.

| Case | Tool | Median s | p95 | Min | Max |
|---|---|---|---|---|---|
| One-step flow | Crampet | 13.21 | 13.52 | 12.86 | 13.53 |
| | Maestro | 17.52 | 18.70 | 16.86 | 19.06 |
| | Maestro, `--no-reinstall-driver` | 20.26 | 22.12 | 16.91 | 22.47 |
| | agent-device | 8.85 | 10.65 | 8.60 | 10.65 |
| | agent-device, runner folder not pinned (n=3) | 10.57 | 19.67 | 10.37 | 20.68 |
| First screen | Crampet (`crampet device`) | 11.08 | 12.56 | 10.44 | 12.88 |
| | Maestro (`maestro hierarchy`) | 12.54 | 16.02 | 10.32 | 16.43 |
| | agent-device (`open`, daemon stopped) | 9.01 | 11.65 | 8.39 | 11.84 |

**Verdict:** agent-device wins by a third. The two extra rows ran after the interleaved ones, so compare them loosely:
they show only that neither setting changes the order.

## 2. Actions

Milliseconds. n=30, except Maestro's snapshot (n=10).

| Path | Action | Crampet median / p95 | Maestro | agent-device |
|---|---|---|---|---|
| In a test | Tap and check the result | **502** / 563 | 1192 / 1219 | 580 / 947 |
| | Tap alone | **500** / 511 | 1064 / 1156 | 798 / 911 |
| | Type (see below) | 1921 / 1968 | 1335 / 1361 | **1230** / 1270 |
| | Check an unchanged screen | 0 / 0 | 135 / 169 | 38 / 65 |
| As an agent | Read the screen | **49** / 69 | 9654 / 10967 | 144 / 170 |
| | Tap and settle | **604** / 632 | – | 1314 / 2245 |
| | Replace a field's text | 2003 / 2044 | – | **1802** / 1853 |
| | Scroll | 3129 / 3230 | – | **1631** / 1896 |

- **Use "tap and check", not "tap alone".** Tools wait in different steps, so a tap on its own flatters whichever one
  waits in the check. As a pair, our lead over agent-device is 13%.
- **Our 0 ms check isn't a measurement.** Within 300 ms of a settled screen the runner reuses that snapshot
  (`reuse_window`, `crates/device/src/session/mod.rs`). That is right for a test, but it doesn't time a check.
- **Typing isn't like for like.** Our step finds the field, clears it and types; the others' append to a focused field.
  On an empty field, as in `sign-in`, focusing and typing takes us **1.5 s** and each of the others **3.4 s**.
- **`scrollUntilVisible` in a test** goes our way: 5.1 s, Maestro 7.0 s, agent-device 6.3 s.
- **Maestro's 9.7 s** is a new process each time. Its MCP server keeps one open; we did not time that.

**Verdict:** we lead on taps and reading the screen, and lose on an agent's scroll (1.9× slower) and on replacing text.

## 3. Journeys

Deterministic runs, n=10 each, tools interleaved, all passing. Seconds.

| Journey | Tool | Median | p95 | Min | Max | CV |
|---|---|---|---|---|---|---|
| `sign-in` | Crampet | 17.86 | 18.85 | 17.58 | 19.39 | 3% |
| | Maestro | 27.88 | 28.61 | 27.10 | 28.83 | 2% |
| | agent-device | 16.47 | 18.58 | 16.28 | 18.59 | 5% |
| `details-sheet` | Crampet | 17.75 | 18.50 | 17.64 | 18.60 | 2% |
| | Maestro | 26.03 | 29.91 | 25.48 | 32.42 | 7% |
| | agent-device | 13.32 | 14.64 | 13.02 | 15.29 | 5% |
| `delete-card` | Crampet | 37.63 | 38.20 | 37.23 | 38.42 | 1% |
| | Maestro | 60.99 | 62.70 | 60.02 | 63.12 | 1% |
| | agent-device | 40.47 | 41.02 | 40.01 | 41.10 | 1% |

**Verdict:** 1.5–1.6× faster than Maestro everywhere. Against agent-device we lose the short journeys by 8% and 33%
and win the long one by 7%. The 4.4 s we lose on `details-sheet` is the 4.4 s we lose at the start.

## 4. Reliability

| Machine | Crampet | Maestro | agent-device |
|---|---|---|---|
| Quiet (`raw/`) | 40/40 | 40/40 | 40/40 |
| Heavily loaded (`raw-loaded/`) | 40/40 | 36/40 | 39/40 |

Passes of the three journeys and the one-step flow. Under load, Maestro's four failures were the first lookup after a
launch, and agent-device's was a timeout on the first tap. Crampet waits for a launched app to answer before its first
step.

**Verdict:** a tie. The loaded run leans our way, but 40/40 against 36/40 is too few runs to call a difference.

## 5. Selector resilience

The same tests, unchanged, against six drifted versions of the app; three journeys each, run once.

| Drift | Crampet | Maestro | agent-device |
|---|---|---|---|
| Button moved to the navigation bar | 3/3 | 3/3 | 3/3 |
| New wrapper views | 3/3 | 3/3 | 3/3 |
| List reordered | 3/3 | 3/3 | 3/3 |
| Labels changed | 2/3 | 2/3 | 2/3 |
| Identifiers renamed | 2/3 | 1/3 | 1/3 |
| New full-screen cover | 1/3 | 1/3 | 2/3 |

- Our extra pass on renamed identifiers comes from a `fallbacks` selector in that flow. The ports have none, as Maestro
  has no such feature.
- agent-device passed `sign-in` with a cover over Home, where the other two failed. We did not establish whether it
  checked before the cover appeared or doesn't notice covers.
- **Failure reports:** all three name the step and the selector. Crampet adds what it tried ("scrolling down reached the
  end after 3 scrolls"). agent-device can add ranked selector suggestions and a way to resume. Maestro saves a
  screenshot and lists generic causes.

**Verdict:** a tie. No tool repairs a drifted test by itself; ours is planned for M11.

## 6. Resources

`delete-card`, mean of 3 runs. Only the tool's own process tree and this simulator's processes are counted.

| Tool | Host CPU | `xcodebuild` CPU | On-device runner CPU | Peak RSS: host / `xcodebuild` / runner |
|---|---|---|---|---|
| Crampet | **1.0 s** | 6.0 s | 23.6 s | **39** / 546 / 396 MB |
| Maestro | 10.9 s | 4.9 s | 26.0 s | 379 / 260 / 476 MB |
| agent-device | 3.9 s | 3.7 s | **7.7 s** | 314 / 257 / 489 MB |

Our runner's CPU is the new frame track. Alternating the CLI from before it (23c8e5f) and with it, 4 runs each:
**7.9 s without, 23.4 s with**, and the same wall time (37.3 s and 37.6 s).

**Verdict:** our host process is the lightest by far. Without the frame track, our runner would match agent-device's.

## 7. Authoring

Five intents (`fixtures/sample-ios-app/evals/authoring.json`), twice each, all on `sonnet`. Crampet used
`scripts/evals.sh`; the others were Claude Code with agent-device's CLI or Maestro's MCP server, told to write and
verify a Maestro flow.

| | Crampet | Claude + agent-device | Claude + Maestro MCP |
|---|---|---|---|
| Tests written | 10/10 | 10/10 | 10/10 |
| Replays passing (3 each) | 30/30 | 30/30 | 30/30 |
| **Fail when the asked-for check is false** | **1/4** | **4/4** | **4/4** |
| Median time (max) | 90 s (115 s) | 64 s (482 s) | 59 s (188 s) |
| Median cost (total) | $0.058 ($0.61) | $0.060 ($0.84) | $0.075 ($0.93) |

- **The check that goes missing.** Two intents name one: the sheet "says the account is in good standing", and a label
  "then says Tapped". We ran each authored test on an app where both are false. Three of Crampet's four passed anyway.
- Crampet's time includes building, and replaying the flow once. It is the steadiest: the others' longest runs were on
  `single-use-card`, whose toast covers a button.
- Crampet keeps the password out of the model's context. The others were given it in the prompt.
- Maestro's replays were 23/30 at first: its driver timed out right after its MCP session released the simulator, always
  on the first replay. The table has the replays from a clean start.

**Verdict:** we lose. Cost and time are close, but a test that can't fail is worth little. Four runs is a small sample;
the cause is in the code, though, not in chance.

LLM spend for the whole benchmark: **$2.44** of the $8 cap, as Claude Code prices it.

## 8. Setup and DX

| | Crampet | Maestro | agent-device |
|---|---|---|---|
| Install | Build from source (~6 min); no release yet | Homebrew: 396 MB, plus `openjdk` (391 MB) | `npm i -g agent-device`, then a plugin each for `test` and for Maestro files |
| Project setup | `crampet init` writes `crampet.yaml` | None | None |
| Builds the app | Yes, every run | No | No |
| First run | ~3 min: builds the app and the driver | ~85 s, app already built | ~40 s, app already built; builds its runner once |
| CI output | JUnit, exit codes, artifacts folder | JUnit, HTML | JUnit, JSON, retries, video |
| On failure | Event log, screenshot, snapshots, crash reports, driver log, frame track | Screenshot, per-command JSON, logs | Divergence report, step timings, logs |
| Analytics | None | On by default; `MAESTRO_CLI_NO_ANALYTICS=1` | None found |

First-run times are from a loaded machine, once each. What tripped us up:

- **Maestro:** iOS launch arguments need the dash in the key (`"-crampetTestMode": true`). Without it the flow runs and
  the app never sees them.
- **agent-device:** killing a run left the simulator claimed until we stopped its daemon.

**Verdict:** agent-device is the quickest to start with. Ours is the only one that needs a compiler.

## 9. Features

The first three from use and their own help. The rest is desk research and was not run: mobile-mcp, Arbigent and
Midscene from their READMEs, Appium and Detox from general knowledge.

| | Crampet | Maestro | agent-device | Appium | Detox | mobile-mcp | Arbigent | Midscene |
|---|---|---|---|---|---|---|---|---|
| Platforms | iOS simulator | iOS, Android, web | iOS, Android, macOS, TV, web | iOS, Android, more | iOS, Android (React Native) | iOS, Android | Android, iOS, web | Web, Android, iOS, HarmonyOS, desktop |
| Tests are | YAML flows | YAML flows | `.ad` scripts, Maestro YAML | Code | JavaScript | None: tools for an agent | AI scenarios | YAML or code with AI steps |
| Runs without an LLM | Yes | Yes | Yes | Yes | Yes | – | Replays, with an AI fallback | Partly: AI finds elements at run time |
| Writes tests from words | Yes, with human approval | Through its MCP server | Through any agent | No | No | – | Yes | Yes |
| Healing | Planned (M11) | No; AI failure analysis | Suggestions and a reviewed repair | No | No | No | AI redoes a changed task | – |
| Parallel devices | Planned (#247) | Yes | Yes | Yes | Yes | Not documented | Yes | Not documented |
| Cloud | No | Yes (paid) | Yes | Many vendors | No | Yes | No | No |
| Licence | MIT | Apache-2.0 | MIT | Apache-2.0 | MIT | Apache-2.0 | Apache-2.0 | MIT |

**Secrets:** Maestro wrote the test password in plain text to `commands.json` and `maestro.log`. We found it in no
run log or artifact of Crampet or agent-device. Maestro and agent-device also take it on the command line, where `ps`
shows it. Separately, Xcode saves the environment it is started with: with the password exported in the shell, it ended
up in the build cache of agent-device's runner. We did not test whether Crampet's builds do the same.

## Where we lose, and what to change

In order of gain for effort. Gains marked "est." are estimates from the timings above, not measurements.

| # | Gap | Cause in our code | Change | Gain | Effort |
|---|---|---|---|---|---|
| [#357](https://github.com/peppesapienza/crampet/issues/357) | Authored tests miss the check they were asked for | `finish` takes assertions on the final screen only (D68, `crates/agent-tools/src/tools/turns.rs`), and `crates/authoring/src/synthesizer/mod.rs` drops a plan step that has no action | Record a check where it happens; report a plan step that ends with no action or check | 1/4 → 4/4 is the goal | M; amends D68 |
| [#360](https://github.com/peppesapienza/crampet/issues/360) | Slow start | `prepare_device` (`crates/engine/src/pipeline.rs`) starts the driver (~5.3 s) only after the build and install | Start it alongside them; don't install twice | 2–3 s a run (est.) | S–M |
| [#359](https://github.com/peppesapienza/crampet/issues/359) | Slow agent scroll; 3 s lost when nothing changes | `settle` (`crates/device/src/session/mod.rs`) follows the fling for ~2.1 s, and waits out its timeout unless the screen changed | A gesture that coasts less; stop early on an unchanged screen | ~1.5 s a scroll, up to 3 s a no-op (est.) | M |
| [#358](https://github.com/peppesapienza/crampet/issues/358) | 3× the runner CPU | Frames polled at 8 a second through the runner (`crates/device/src/screen_frames.rs`) | A lower rate or a cheaper source; decide for CI | Up to 15 CPU-s a run | S–M |
| [#361](https://github.com/peppesapienza/crampet/issues/361) | Slow reruns of one flow | Every run starts and stops the driver (`crates/device-ios/src/driver/process.rs`) | Keep it running between runs, opt-in | 5–6 s a rerun (est.) | L; likely an ADR |
| [#362](https://github.com/peppesapienza/crampet/issues/362) | Slow text replacement | Select-all, delete and type are separate events (`drivers/ios/CrampetDriverUITests/ActionPerformer.swift`) | One event | ~0.5 s a replacement (est.) | S |

- **The scroll doesn't hit `settle_timeout`**, though 3.1 s against a 3 s limit looks like it. The driver's log has the
  gesture at ~1.0 s, then ~10 polls over ~2.1 s. A scroll that does time out, at the end of the list, takes ~4.1 s.
- **Clearing state isn't the problem we thought** ([#246](https://github.com/peppesapienza/crampet/issues/246)):
  reinstalling costs ~0.55 s.
- **Not ours to fix:** the first snapshot after a launch takes ~3.3 s while the app loads its accessibility support
  ([#248](https://github.com/peppesapienza/crampet/issues/248)).
- **Already planned:** healing (M11) and parallel simulators (#247).

## Where we win: a candidate budget

Proposed limits for this machine when quiet, ~10% above today's medians.

| Metric | Today | Limit |
|---|---|---|
| Tap and check | 0.50 s | 0.55 s |
| Read the screen (agent) | 49 ms | 70 ms |
| Tap and settle (agent) | 0.60 s | 0.67 s |
| `delete-card` | 37.6 s | 41 s |
| One-step flow | 13.2 s | 14.5 s, then 11 s after #360 |
| Passes, quiet or loaded | 40/40 | 40/40 |
| Host process: CPU, RSS | 1.0 s, 39 MB | 1.5 s, 60 MB |

## Corrections

What the harness got wrong along the way, all fixed before the numbers above:

- The first run overlapped heavy work on the machine, so every timing was taken again. Only its pass counts are used
  (§4), and its resilience results (§5), which are passes and failures.
- Resource use was first matched by process name, which counted other simulators on the machine.
- The first agent-device authoring run scored 0/3: our permission rules blocked its check, and we left its session
  holding the simulator. It was discarded and run again (its $0.06 is in the total).

## Raw data

`raw/<category>.ndjson`, one row per measurement; `scripts/bench/run.sh --summarize docs/benchmarks/2026-12-16` prints
the tables. `authored.ndjson` holds the clean replays and the broken-app runs, `frame-track.ndjson` the comparison in
§6. That comparison and the breakdown of the start were one-off scripts, not harness categories.
