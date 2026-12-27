---
name: crampet-ticket
description: Work one Crampet GitHub issue end to end in its own session and branch, from reading the issue to a checked, committed change and a report in a fixed shape. Use when a session is started for an issue ("/crampet-ticket 143", "work on #143"), or when dispatching sessions for a batch of tickets, so the brief only needs what's specific to each ticket.
argument-hint: <issue number>
---

# Work one ticket

You own **one issue, on one branch**. Follow AGENTS.md for the code itself. This skill covers how to
work alongside other sessions on the same Mac and how to hand the result back. A brief from the
session that started you overrides any step here.

## 1. Understand it

- Read the issue with `gh issue view <N> --comments`. Note its milestone and the issues it depends
  on or blocks.
- Its acceptance criteria say when you're done, and each edge case needs its expected result. An older
  issue may not have these sections: work out the criteria yourself and put them in your report.
- An open question that changes what you build goes to the owner before you build that part.
- Read the doc sections it touches (AGENTS.md, Docs index), and look up any decision it cites
  (`grep -rn '^| D44 ' docs/decisions/`).
- If the issue conflicts with a recorded decision or an ADR, build the part that doesn't and leave
  the conflict for the owner (step 7). Don't reopen the decision yourself.

## 2. Check before you start

- Run `git log --oneline origin/main..HEAD`. Commits that aren't yours are in your base and will
  ride along in a PR, so name them in your report.
- Check the prerequisites the work needs:
  - The user's Claude login (ADR-0017), for agent roles and evals.
  - `fixtures/sample-ios-app/.crampet/env/local.env`, for fixture runs.
  - Computer-use access, for looking at the app.

  If one is missing, stop and report it rather than working around it.

## 3. Stay in your lane

- **Scope:** only this issue. If the work needs an adjacent issue, or you're asked for one, it goes
  on a new branch from `origin/main` (or stacked, if it depends on this one), so each PR closes one
  thing. If the brief puts an issue on hold, don't build it, even if it looks small.
- **Shared files:** several sessions edit at once. Keep changes to the shared seams additive and
  small, and never reorder or reformat them:
  - `crates/engine/src/lib.rs`
  - the app shell (`crates/features/src/window/`)
  - the root `Cargo.toml` and `Cargo.lock`
  - tool registries in `crates/agent-tools`
  - the big docs (06, 08, 09)

## 4. Use your own simulator

Only when the work needs one (device, driver or execution changes, fixture runs, E2E):

```bash
udid=$(xcrun simctl create "crampet-<N>" "iPhone 17")
CRAMPET_E2E_DEVICE_ID=$udid scripts/check.sh --e2e
xcrun simctl delete "$udid"      # always, when you're done or giving up
```

The Mac is shared, so run one simulator at a time. If a boot, install or `simctl` call times out,
retry once. If it times out again, report it as load on the Mac, not as a bug in your change.

## 5. Build, then check

Build it the way AGENTS.md says. When you change a boundary, an interface or the flow format,
update its doc as well. Then use the `crampet-checks` skill (`scripts/check.sh --fix`),
and run what the issue lists under "Tests to run".

For a UI change, try to see it in the running app. If you can't (no access, a black display, a
locked screen, another worktree's Crampet already running), say so. Don't imply that you looked.

## 6. Review once, then commit

- Review the finished diff once: run `/simplify`, or for a small diff, read it yourself.
- Don't end your turn while review agents or background commands are still running. Wait for all
  of them to finish, apply what's worth it, and report once. Turns that only say "two of four in"
  wake whoever started you for nothing.
- Commit with the AGENTS.md conventions:
  - `Closes #N` when the issue is done, `Refs #N` when part of it is left.
  - No co-author trailer.
  - Squash fixups.
- **Don't push or open a PR** unless you're asked to.

## 7. Report

End with this shape, so the session that started you can merge reports into one table:

```
#<N> <title>: done | partial | blocked
Branch: <branch>  Commits: <sha> <subject>, …  (Closes|Refs #N; not pushed)
Checks: <the summary block from scripts/check.sh>
Criteria: <met>/<all>; <each one not met, and why>
Not covered: <a test the issue lists that you didn't run / E2E not run / not seen in the app / …>
Left out: <what the issue asks for that isn't built, and why>
Needs the owner: <decisions, conflicts with D-numbers, settings only they can change>
Overlaps: <shared files touched, which other open branches will likely conflict>
```

Leave out the lines that are empty, but keep `Checks`, `Criteria` and `Not covered`.
