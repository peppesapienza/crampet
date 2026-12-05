---
name: crampet-checks
description: Run Crampet's pre-push checks (format lint, the core/ui/cli tests, the Linux import check, the app, driver and fixture builds, the Rust workspace's fmt, clippy and tests, the driver contract, commit messages) picked from what the change touches, and report them in one shape. Use before committing, pushing, opening a PR, or saying that work is done or that checks pass.
---

# Crampet checks

CI runs by hand only (AGENTS.md, Current state), so these checks are the gate. Run them with the script,
not command by command, so every report covers the same set:

```bash
scripts/check.sh --fix     # formats (swift format, cargo fmt), then runs what the change since origin/main needs
scripts/check.sh --list    # shows which checks it would run
```

- It picks checks from the paths changed since `origin/main` (committed, staged and untracked).
  A core change also runs the ui and cli tests and the app build, because they link core.
- `--base <ref>` when your branch stacks on another one. `--all` runs everything.
- The Rust checks (`rust-fmt`, `rust-clippy`, `rust-test`: `cargo nextest`, which also runs the
  dependency-rule test) run when `Cargo.toml`, `Cargo.lock`, the toolchain files, `crates/`,
  `contracts/`, `fixtures/` or `packages/ui/Fixtures/` change: the crates' tests read those golden
  files. A `contracts/driver/` change also runs the Swift `DriverContractTests` (`driver-contract`),
  unless a core change already runs all of core's tests. The script finds rustup's cargo itself.
- `--parity` builds the Rust CLI (`crates/cli`) and runs `scripts/parity/compare.sh` against
  `contracts/baseline/`; with `--e2e` it runs the soak on `CRAMPET_E2E_DEVICE_ID` too. Until a Rust
  CLI exists it reports `skip`, which isn't a pass: say so.
- `--e2e` adds the simulator suites. Set `CRAMPET_E2E_DEVICE_ID` to your own simulator first; never
  use the default "iPhone 17" from a worktree, another session may be on it.
- A failed check prints its last 30 lines; the full log is `.build/checks/<check>.log`.

## Reporting

Paste the script's summary block as it printed it. Don't paraphrase it ("tests pass") and don't
claim a check it didn't run. Then say plainly what it doesn't cover:

- the simulator suites, unless you passed `--e2e`;
- the Linux build (`docker run … scripts/build-linux-modules.sh`), which only matters when you
  changed a Linux-safe module's imports or dependencies;
- the Rust workspace on Linux and Windows (`docker run --rm -v "$PWD":/src -w /src rust:1.100 cargo
  test --workspace` for Linux; `rust.yml` covers all three OSes on a PR);
- the parity comparison, unless you passed `--parity` and a Rust CLI exists;
- whether anyone saw a UI change in the running app.

When a check fails for a reason outside your change (a `simctl` or build timeout under load, a test
that fails on `origin/main` too), rerun that check once. If it fails again, report it as an
environment failure with the log line, rather than retrying in a loop or skipping it.
