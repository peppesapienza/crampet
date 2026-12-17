# Benchmarks

Crampet measured against other mobile e2e tools on the fixture app (`fixtures/sample-ios-app`), so we can tell
where the architecture costs us and catch regressions across releases. Each run is a dated folder:

| Run | Tools | Headline |
|---|---|---|
| [2026-12-17](2026-12-17/README.md) | Crampet 3c015b3 | With iOS's background services off, a run just after a boot takes 26 s instead of 45 s, and the simulator 0.8 GB instead of 3.1 GB |
| [2026-12-16b](2026-12-16b/README.md) | Crampet 16137e4, Maestro 2.13.0, agent-device 0.22.4 | After the first fixes: 1.5 s faster to start, ahead on `sign-in` and `delete-card`; agent-device still starts ~5 s sooner |
| [2026-12-16](2026-12-16/README.md) | Crampet d6ff166, Maestro 2.13.0, agent-device 0.22.4 | Faster than Maestro on every journey; behind agent-device at the start, ahead on long journeys; authored tests often miss the check they were asked for |

A run folder holds `README.md` (tables, verdicts, caveats, and what to change), `environment.md` (versions and
hardware) and `raw/<category>.ndjson` (one row per measurement, the source of every table).

## Rerunning

The harness is `scripts/bench/run.sh` (stdlib Python under it, in `bench.py`). It runs one tool at a time on one
simulator, interleaving the tools from one iteration to the next so background load hits each alike.

1. Install the tools from their official sources, with analytics off (the harness sets the variables again):
   - Maestro: `brew tap mobile-dev-inc/tap && brew install mobile-dev-inc/tap/maestro` (pulls Homebrew's
     `openjdk`); `MAESTRO_CLI_NO_ANALYTICS=1`.
   - agent-device (Callstack, [callstack/agent-device](https://github.com/callstack/agent-device)):
     `npm i -g agent-device`, then `agent-device plugins add @agent-device/replay` and
     `agent-device plugins add @agent-device/maestro` (its `test` runs Maestro-format YAML);
     `AGENT_DEVICE_NO_UPDATE_NOTIFIER=1`.
   - Crampet: `cargo build --release -p crampet-cli` (the harness reads `$CARGO_TARGET_DIR/release/crampet`).
2. Make your own simulator and boot it: `xcrun simctl create crampet-bench "iPhone 17" <iOS runtime>`. Close
   other simulators and heavy work, or the numbers mean little.
3. Put `TEST_USER_EMAIL` and `SECRET_TEST_USER_PASSWORD` in `fixtures/sample-ios-app/.crampet/env/local.env`
   (gitignored; any non-empty values sign in).
4. Run the categories, then print the tables:

   ```bash
   scripts/bench/run.sh --env > docs/benchmarks/<date>/environment.md
   scripts/bench/run.sh --device <udid> --category coldstart,actions,flows,resources,resilience --n 10
   scripts/bench/run.sh --device <udid> --category authoring --budget 8      # spends LLM credits
   scripts/bench/run.sh --device <udid> --category authored                  # replays them, and on a broken app
   scripts/bench/run.sh --summarize docs/benchmarks/<date>
   ```

   `--tool crampet` (or a comma list) runs one tool, `--journeys` some journeys, `--out` another folder. Logs,
   scratch copies of the fixture and each tool's artifacts go to `.build/bench/`. The rows in `raw/` have secrets
   scrubbed, but `.build/bench/` and `~/.maestro/tests/` don't: Maestro logs the password. Delete them afterwards.

## Adding a run

Make `docs/benchmarks/<yyyy-mm-dd>/`, run the steps above into it, copy the previous run's README as the template
and update its numbers, verdicts and the issues it links. Add a row to the table above. Compare with the previous
run's `raw/` before calling anything a regression: the machine and its load are part of the result
(`environment.md`).

## What's ported, and how

- The journeys are the fixture's own flows (`auth.sign-in`, `home.details-sheet`, `pay.delete-card`, which calls
  `pay.single-use-card` and `auth.sign-in`). Their Maestro ports are in `scripts/bench/ports/maestro/`; agent-device
  runs the same files through its Maestro engine (`agent-device test --maestro`), because its native `.ad`
  scripts can't pass launch arguments or clear the app's state, which every journey needs.
- The microbenchmarks are flows that repeat one action 30 times (`scripts/bench/ports/crampet/` and
  `scripts/bench/ports/maestro/micro/`), plus the agent path: `crampet device` tool calls against
  `agent-device` commands, one at a time.
- Selector resilience uses the fixture's launch-time variants and two patches in `scripts/bench/variants/`
  (`wrapper-view`, `reordered-list`), applied to a scratch copy: the fixture itself never changes.
- `broken-checks.patch` makes false the two checks the authoring intents name. A test that still passes on that app
  isn't testing what it was asked to.

## Uninstalling the other tools

```bash
brew uninstall maestro openjdk && brew untap mobile-dev-inc/tap && rm -rf ~/.maestro   # keep openjdk if you use it
agent-device daemon stop; npm uninstall -g agent-device && rm -rf ~/.agent-device
```
