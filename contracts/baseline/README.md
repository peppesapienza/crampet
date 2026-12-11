# The parity baseline

What the Swift build did, captured so that each step of the Rust port was measured against it
([13 §8](../../docs/13-rust-rebuild.md#8-how-parity-is-checked), #291). The Swift build is gone (M8), so it's now
the record of what a build must still do. Everything here is generated: don't edit it by hand.

| Path | What | Compared by |
|---|---|---|
| `tests/<Target>.tsv` | Every Swift Testing `@Test` of the Swift tree, keyed `<Target>/<Suite>/<test>`, with its result on the commit it was captured on (`passed`, `failed`, `skipped`: the E2E tests, gated by `CRAMPET_E2E=1`). `tests/summary.tsv` has the counts. It can't be regenerated. | the crates' ported tests, by name |
| `cli/cases.tsv`, `cli/cases/<case>.txt` | The CLI's surface: `--help` for the root and every subcommand (found by walking the help), the error cases (unknown command, malformed options, no project), and `inspect`, `env list`, `run --env`/`--flow` errors over the fixture. Each case is the command, its exit code, stdout and stderr, normalised. | `compare.sh` |
| `golden.tsv` | The tracked golden files with their SHA-256: the fixture's flows and `crampet.yaml`, the recorded sessions and their evidence, the agents' prompts and schemas, and `contracts/`. | the crates' tests (they read the same set); `compare.sh` checks the baseline isn't stale |
| `run/` | The run path: `scripts/soak-fixture.sh` over the fixture's six flows on a simulator. `soak.tsv` per run (exit code, wall seconds), `summary.tsv` (passed, how many passed runs wrote the same shape, the passed runs' wall min/median/max), `flows.tsv` (per flow over the passed runs, durations in ms from the index), `shape.txt` (what a run writes: the session folder's files, `events.ndjson`'s event types in order, the index schema and the rows the run adds) and `report.txt` (a passed run's output). | `compare.sh --e2e` |

## Regenerate

```bash
scripts/parity/capture-baseline.sh                     # the CLI and the golden files
scripts/parity/capture-baseline.sh --only cli          # one part: cli, golden or run
xcrun simctl create crampet-parity "iPhone 17"         # once: a simulator no other session uses
scripts/parity/capture-baseline.sh --only run --device-id <udid> --runs 20   # ~45 min, more on a loaded Mac
```

The run path needs `fixtures/sample-ios-app/.crampet/env/local.env` (gitignored). The fixture has no backend,
so any non-empty values do:

```bash
printf 'TEST_USER_EMAIL=qa@example.com\nSECRET_TEST_USER_PASSWORD=crampet-fixture\n' \
  > fixtures/sample-ios-app/.crampet/env/local.env
```

Regenerate a part when the behaviour it captures changes on purpose (a fixture, a CLI message), in the same
commit, so the diff shows it.

## The normaliser

`parity_normalise` in [scripts/parity/lib.sh](../../scripts/parity/lib.sh), which writes the baseline, and its port in
[crates/parity](../../crates/parity/src/normalise.rs), which compares with it, replace, in CLI output and run reports:
the checkout with `<ROOT>`, a case's scratch folder with `<TMP>` (both spellings macOS gives it, with and without
`/private`), `$HOME` with `<HOME>`, UUIDs with `<UUID>`, ISO-8601 timestamps with `<TIME>`, and shown durations
(`0.4 s`, `1 min 2.3 s`, `120 ms`) with `<DUR>`. The run shape leaves out what differs per run instead (ids, times,
durations, sizes, snapshot ids). Each CLI case runs in an empty scratch folder with stdin closed. On Windows the
port also reads that OS's spelling of the same output: CRLF line ends, the paths with either separator and any
drive-letter case, `\` after a path placeholder, and `crampet.exe` for the program. A change to a rule goes in both.

## Measuring a build

**A crate.** Its tests were ported from the rows of `tests/<Target>.tsv`: the Swift test
`CrampetFlowsTests/FlowCodecTests/decodesAStep()` is `flow_codec_tests::decodes_a_step` (same name in snake_case,
a module per suite), with its parameterised cases. The crate's tests read the golden files in `golden.tsv` for
their context and compare bytes.

**The CLI.**

```bash
scripts/parity/compare.sh --cli target/debug/crampet
scripts/parity/compare.sh --cli target/debug/crampet --e2e --device-id <udid>   # and the soak
```

It prints one `PASS`, `DIFF`, `NOTE` or `SKIP` line per check and exits 0 when nothing differs, 1 on a difference, 2 when it
couldn't compare; the outputs and a `.diff` per difference are in `.build/parity/compare/`. The checks:

- **Golden files** hash as in `golden.tsv` (a `DIFF` here means the baseline is stale, not the binary wrong).
- **Commands**: the binary's help tree has the same pages as the baseline's.
- **CLI cases**: every case byte for byte after normalising. A case whose output needs a macOS host (the fixture
  is an iOS app: `inspect` reads it with Xcode, and `run` checks the host before the environment or the flow)
  is a `SKIP` elsewhere, named with its reason, and so is `inspect` of the fixture under an
  Xcode older than 27, which can't read its `project.xcproj` (GitHub's macOS runners); the rules are
  `Case::host_dependency` in `crates/parity`.
- **Run path** (`--e2e`): no more runs fail than the baseline's rate allows over as many runs, plus one, and each
  failed run is listed as a `NOTE` with its log, for a human to read; every passed run writes the same shape, and
  it's the baseline's; the report is the baseline's; the passed runs' median wall time and each flow's median
  duration are within the **tolerance**: slower than the baseline by more than 20% *and* 1 s is a `DIFF`; faster by
  as much is a `NOTE`, not a failure. Min and max aren't compared: the first run builds and boots the simulator,
  and load on the Mac moves them.

The baseline's soak, from the Swift build (iPhone 17 simulator, iOS 27.2, a Mac shared with other sessions): 18/20 runs
passed, median 114 s. Both failures were the simulator under load, not a flow: a `simctl launch` that timed out
after 60 s (run 4) and XCTest's "Lost connection to the application" (run 8), as in the M1 soak (#21). The 18
passed runs wrote byte-identical shapes.

`scripts/soak-fixture.sh` runs the soak alone.

## Accepted differences

Where the Rust build differs from the Swift one it replaced (D79): only where no contract can tell, or where it's
better for the user.

| Difference | Swift | Rust |
|---|---|---|
| An MCP tool's invalid arguments: the text after `Invalid arguments for <tool>: ` | Swift's `DecodingError` | serde's wording |
| The MCP endpoint's protocol errors: the bodies of a 405 and of an unknown method | the MCP Swift SDK's | `rmcp`'s |
| Stopping the HTTP server with requests in flight | drops them | answers them, then closes their connections |
| How the CLI's help and usage errors are made. The output doesn't differ, byte for byte, as the CLI cases check | swift-argument-parser | clap's builder API, rendered from a static spec |
| The format of a window's restored route. No build reads the other's window state | SwiftUI's `Codable` form | its own |
| The live device mirror's frame at a given moment. Both show the newest frame the driver sent; when it lands on screen depends on each UI's timing (#317) | SwiftUI's next update | GPUI's next frame |
| The app's icon on the Welcome screen, until M13 packages the app (#317) | the bundle's `AppIcon` | a stand-in tile |

## Portability

The comparison is `crampet-parity` (`crates/parity`), so it runs on macOS, Linux and Windows; `compare.sh` builds
and runs it, and `cargo run -p crampet-parity -- --cli <crampet>` does the same without bash. CI's `rust.yml` runs
it on all three. The run path (`--e2e`) needs macOS (a simulator, the store in
`~/Library/Application Support/Crampet`), whose system SQLite it reads the index with. `capture-baseline.sh` and
`lib.sh`, which write the baseline, are bash with `perl`, `jq`, `sqlite3` and `shasum`, and run on a Mac.
