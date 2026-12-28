# Contributing to Crampet

Crampet is MIT licensed and open to contributions. If you are a coding agent, read [AGENTS.md](AGENTS.md) first:
it holds the architecture, the hard boundaries and the conventions. This file covers the human workflow.

## Setup

- [rustup](https://rustup.rs), which installs the toolchain `rust-toolchain.toml` pins, and
  [cargo-nextest](https://nexte.st). On Linux, GPUI's system libraries
  ([.github/workflows/rust.yml](.github/workflows/rust.yml) lists them).
- For the iOS driver, the fixture app and running iOS flows: macOS 27 with Xcode 27 and an iOS Simulator runtime.
  Unit tests don't need them.
- Clone, then enable the commit hook once:

```bash
git config core.hooksPath .githooks
```

## Build and test

Before pushing, run `scripts/check.sh`: it runs the checks your change touches since `origin/main` (`--list`
prints the plan, `--fix` formats first, `--e2e` adds the simulator suites). CI covers the Rust workspace and commit
messages only, so this is the gate for the rest. The individual build, test and format commands are in [AGENTS.md › Commands](AGENTS.md#commands).

E2E tests drive a simulator against `fixtures/sample-ios-app` and are off unless `CRAMPET_E2E=1`; parallel runs
each need their own simulator in `CRAMPET_E2E_DEVICE_ID` ([AGENTS.md › Conventions](AGENTS.md#conventions)).

## Formatting

`cargo fmt` for Rust, and clippy must pass with `-D warnings`. The driver and the fixture app use the toolchain's
`swift format` with the repo's `.swift-format`; the lint must pass with `--strict`. `scripts/check.sh --fix` formats
both. The exact commands are in [AGENTS.md](AGENTS.md#commands).

## Commits

[Conventional Commits](https://www.conventionalcommits.org/en/v1.0.0/): `type(scope)!: subject`. The body
links an issue on its own line, `Closes #N` or `Refs #N`. The hook checks this, and so does CI on each PR. PRs are
rebase-merged, so squash `fixup!` and `wip` commits first. Details: [AGENTS.md](AGENTS.md#conventions).

## Architecture decisions

A decision that changes a boundary, an interface or the flow format gets an ADR, and the matching doc in
[docs/](docs/README.md) is updated. The process and template are in [docs/adr/README.md](docs/adr/README.md).
Owner decisions are listed in [docs/11-decisions.md](docs/11-decisions.md); ask before reopening one.

## How work is tracked

Work is GitHub issues, each with a milestone and an `area:` label, on the
[project board](https://github.com/users/peppesapienza/projects/3); create one before a change that has none. The
issue forms ask for what a ticket needs: one sentence, a description, acceptance criteria, edge cases and the tests to
run. With Claude Code, `/crampet-write-ticket` writes or refines one. Pick
from the "Ready" column or the current milestone ([docs/10-roadmap.md](docs/10-roadmap.md)).
