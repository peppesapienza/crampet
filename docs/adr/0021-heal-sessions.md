# 0021 — A heal is its own session, after the run

**Status:** Accepted (owner delegated the choice, 2026-12-28) · Builds on 0005

## Context
[ADR-0005](0005-healing-produces-proposals.md) and [07-healing](../07-healing.md) say what healing does, not where it
runs. ADR-0004 planned to keep the device at the failing step while the run waited. Three facts change that:

- Healing first runs the failed flow again from clean state. That run ends at the failing step, so it puts the device
  there by itself, whatever happened in between.
- One cause fails many flows. If the sign-in button changes, every flow that calls `auth.sign-in` fails at the same step.
- One UI change can break steps in two flow files: first a step of a called flow, then one of its caller.

## Decision
1. **Healing starts after the run has ended.** The run's results come first, and a run doesn't change when healing is
   off (boundary 4). `crampet heal <run-id>` is the same code, started later.
2. **A heal is a session of its own** (`HealSession`), with its own folder, lock and `events.ndjson`. It prepares its
   device like any session and uses a kept driver when there is one (ADR-0019, ADR-0020).
3. **One session per cause.** Failures are grouped by the flow that owns the failing step and the step's id. The first
   flow of the group is reproduced and verified; the others are listed as also failing.
4. **The session starts by reproducing**, unless the plain rules already class the failure (a crash, the environment).
   The device session of that run stays open for the Healer.
5. **A proposal holds one or more repairs**, at most one per flow file. When verification fails at a *later* step, the
   first repair stands and the new failure is triaged and healed too. A session makes at most 3 repairs, and tries a
   step at most twice.
6. **A repair patches the flow that owns the failing step**, which may be a called flow. Verification runs the flow
   that failed, with every repair in place, `defaults.verificationRuns` times.
7. **A session makes at most one proposal**, and the proposal has the session's id. `proposal.json` in the session's
   folder is the record, and `decision.json` beside it is added by the person's (or the policy's) decision. The index
   has a row for each heal, which can be rebuilt from them (D37).
8. **The caller starts the heals**: the CLI and the app ask `Engine` what a finished run has to heal, then start each
   one. They run one after another on one device.
9. **The Triager reads text only**: the redacted agent views of the two screens (D5), never a screenshot, because a
   picture can't be redacted (boundary 7).

## Alternatives
- **Heal inside the run, at the failing step** (ADR-0004's plan): the other flows would wait minutes for an agent, the
  run's code would hold the agents, and a later `crampet heal` would need a second way in.
- **One session per failed flow**: six agents would repair the same button, and make six proposals for one file.
- **One patch per proposal**: a change that breaks two files could never be verified, since the flow fails until both
  are repaired.

## Consequences
+ `RunPipeline` knows nothing about healing.
+ The rerun, triage and repair are tested with fakes, with no run.
− A heal builds and prepares the device again: about 7 s with a kept driver, 11 s without.
− If the app was built again since the run, the failure may be gone. The session then ends as `resolved`, not `flaky`.
− Two proposals of one run can touch the same file. Accepting one makes the other `superseded`.
