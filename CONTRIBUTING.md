# Contributing to Crampet

Crampet is MIT licensed and open to contributions. If you are a coding agent, read [AGENTS.md](AGENTS.md) first:
it holds the architecture, the hard boundaries and the conventions. This file covers the human workflow.

## Setup

- macOS 27 with Xcode 27 (the Swift 6.4 toolchain ships with it).
- An iOS Simulator runtime, for the driver and E2E tests. Unit tests don't need one.
- Clone, then enable the commit hook once:

```bash
git config core.hooksPath .githooks
```

## Build and test

Before pushing, run `scripts/check.sh`: it runs the checks your change touches since `origin/main` (`--list`
prints the plan, `--fix` formats first, `--e2e` adds the simulator suites). CI is manual for now, so this is the
gate. The individual build, test and format commands are in [AGENTS.md › Commands](AGENTS.md#commands).

E2E tests drive a simulator against `fixtures/sample-ios-app` and are off unless `CRAMPET_E2E=1`; parallel runs
each need their own simulator in `CRAMPET_E2E_DEVICE_ID` ([AGENTS.md › Conventions](AGENTS.md#conventions)).

## Formatting

Use the toolchain's `swift format` with the repo's `.swift-format` (2-space indent, 100 columns).
`scripts/check.sh --fix` formats; the lint must pass with `--strict`. The exact commands are in
[AGENTS.md](AGENTS.md#commands).

## Commits

[Conventional Commits](https://www.conventionalcommits.org/en/v1.0.0/): `type(scope)!: subject`. The body
links an issue on its own line, `Closes #N` or `Refs #N`. The hook checks this. PRs are rebase-merged, so
squash `fixup!` and `wip` commits first. Details: [AGENTS.md](AGENTS.md#conventions).

## Architecture decisions

A decision that changes a boundary, an interface or the flow format gets an ADR, and the matching doc in
[docs/](docs/README.md) is updated. The process and template are in [docs/adr/README.md](docs/adr/README.md).
Owner decisions are listed in [docs/11-decisions.md](docs/11-decisions.md); ask before reopening one.

## How work is tracked

Work is GitHub issues, each with a milestone and an `area:` label, on the
[project board](https://github.com/users/peppesapienza/projects/3); create one before a change that has none. Pick
from the "Ready" column or the current milestone ([docs/10-roadmap.md](docs/10-roadmap.md)).
