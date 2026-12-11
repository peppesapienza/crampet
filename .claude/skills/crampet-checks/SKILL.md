---
name: crampet-checks
description: Run Crampet's pre-push checks (the Rust workspace's fmt, clippy and tests, Swift format lint, the driver and fixture builds, the driver contract, commit messages) picked from what the change touches, and report them in one shape. Use before committing, pushing, opening a PR, or saying that work is done or that checks pass.
---

# Crampet checks

CI covers only the Rust workspace (AGENTS.md, Current state), so these checks are the gate. Run them with the
script, not command by command, so every report covers the same set:

```bash
scripts/check.sh --fix     # formats (cargo fmt, swift format), then runs what the change since origin/main needs
scripts/check.sh --list    # shows which checks it would run
```

- It picks checks from the paths changed since `origin/main` (committed, staged and untracked).
- `--base <ref>` when your branch stacks on another one. `--all` runs everything.
- The Rust checks (`rust-fmt`, `rust-clippy`, `rust-doc`, `rust-test`: `cargo nextest`, which also runs the
  dependency-rule test) run when `Cargo.toml`, `Cargo.lock`, the toolchain files, `crates/`,
  `contracts/` or `fixtures/` change: the crates' tests read those golden files. The script finds
  rustup's cargo itself.
- `rust-deps` (`cargo deny`, installed with `cargo install --locked cargo-deny`) runs when a manifest, `Cargo.lock` or
  `deny.toml` changes.
- The Swift checks (`format`, `driver`, `fixture`) run when the iOS driver or the fixture app change,
  and need a Mac. A change to the driver's package or `contracts/driver/` also runs its tests
  (`driver-contract`).
- `--parity` builds the CLI and runs `scripts/parity/compare.sh` against `contracts/baseline/`; with
  `--e2e` it runs the soak on `CRAMPET_E2E_DEVICE_ID` too.
- `--e2e` adds the simulator suites, one test at a time. Set `CRAMPET_E2E_DEVICE_ID` to your own
  simulator first; never use the default "iPhone 17" from a worktree, another session may be on it.
- A failed check prints its last 30 lines; the full log is `.build/checks/<check>.log`.

## Reporting

Paste the script's summary block as it printed it. Don't paraphrase it ("tests pass") and don't
claim a check it didn't run. Then say plainly what it doesn't cover:

- the simulator suites, unless you passed `--e2e`;
- the Rust workspace on Linux and Windows (`docker run --rm --init -v "$PWD":/src -w /src rust:1.100 cargo
  test --workspace` for Linux; `rust.yml` covers all three OSes on a PR);
- the parity comparison, unless you passed `--parity`;
- whether anyone saw a UI change in the running app.

When a check fails for a reason outside your change (a `simctl` or build timeout under load, a test
that fails on `origin/main` too), rerun that check once. If it fails again, report it as an
environment failure with the log line, rather than retrying in a loop or skipping it.
