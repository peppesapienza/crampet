# 07 — Self-healing

> **Status:** M11 is being built. `Engine` heals a run's failure into a stored proposal; the CLI starts the heals,
> reviews them and applies what `auto` allows ([08 §4](08-interfaces.md#4-cli-crampet)), and the app shows them in its
> Heal inbox. `--ci` writes no files for its proposals yet (#55).

Self-healing is the product's core promise and its biggest risk: **a test that "heals" a real bug into a pass is
worse than no test.** Every design choice here optimises for heal *precision* over heal *rate*.

Prior art: agent-device shipped automatic selector rewriting on replay (`replay -u`) and later turned it into a no-op,
because silent rewrites rarely helped and risked binding tests to the wrong element. Crampet healing is intent-aware,
agent-driven and verified, and it produces a **proposal**, not a rewrite. See [ADR-0005](adr/0005-healing-produces-proposals.md).

## Pipeline

A heal is a session of its own, which starts after the run has ended ([ADR-0021](adr/0021-heal-sessions.md)). One
session handles one cause: failures at the same step of the same flow file are one group.

1. **Divergence.** The runner fails a step and records the step id, the expectation, the error code, a snapshot, a
   screenshot and a crash report if any (`divergence.snapshot.json`, `divergence.png`, `crash.ips`).
2. **Deterministic checks (no LLM)**
   - A crash report of the app → `regression`; of another process → `environment`.
   - The flow's result is `error`, or the build, install, boot or driver failed → `environment`.
   - Without a report, a `failed` flow whose app isn't running → `regression`.
   - Otherwise the flow runs again from clean state (the *reproduction*):
     - passes → `flaky`, or `resolved` when the app's build isn't the run's;
     - fails at the same step → continue to triage;
     - fails at a different step → recorded as flaky, and the new failure goes to triage.
3. **Triage (LLM, one structured call, text only).** Compares the failing screen with the last-green evidence of the
   same step and with the step intent. Output: `{class, confidence, rationale}`. A confidence under 0.7, or `unknown`,
   ends as `NeedsHuman` (D87), and so does `flaky`, which only running the flow again can show.
4. **Heal (drift only).** The Healer gets the live device session, which the reproduction left at the failing step, and
   the **step intent**. It must achieve the same intent, leave the app where the *next* step expects it, and return a
   JSON Patch of the flow that owns the step via `propose_patch`.
5. **Invariant checks on the patch (code, no LLM; `crates/healing/src/heal_patch.rs`)**
   - It must not modify or remove `locked` steps or assertion steps, not even an assertion's selector, so the number
     of assertions can't fall.
   - Allowed changes: selectors and fallbacks, platform overrides, adding `waitFor`, adding an `optional` dismissal
     step, inserting steps that reach the same intent (e.g. a new intermediate screen), and changing scroll direction or count.
   - Everything else is refused: the flow's own fields, and an existing step's intent, action, `optional`,
     `timeoutMs`, `locked` or `note`. So is removing or reordering steps, or inserting a `locked` one (only a person
     locks a step).
   - Size limit (default ≤ 5 ops). Anything larger is escalated to `NeedsHuman` as "journey changed".
6. **Verification.** The flow that failed runs N times from clean state (default 3) with the repairs in place, and all
   runs must pass.
   - It fails at the same step: the Healer is told why and tries once more, then `NeedsHuman`.
   - It fails at another step: the repair stands, and the new failure goes to triage (3 repairs at most per session).
   - The app crashes: `SuspectedRegression`.
   - The device or the driver fails: `environment`, and the patch isn't blamed.
7. **Proposal.** The repairs (one per flow file, as patch and YAML diff), before/after screenshots, the recording,
   triage rationale and cost. It is `superseded` when one of its flow files has changed since (D23).
8. **Application**, governed by policy (below). Accepting writes every flow file of the proposal in canonical form,
   or none, and only a pending proposal can be accepted. Any undecided one can be rejected.

If the Healer can't reach the intent (the element is genuinely gone, an error screen is shown, …) the session ends
as `SuspectedRegression`, with the exploration trace as evidence. That makes a useful bug report with no patch.

## Heal policy (`crampet.yaml → healing`)

```yaml
healing:
  mode: propose            # off | propose | auto — default: propose (decision Q5)
  autoApply:               # only consulted when mode: auto
    maxOps: 2
    allowedOps: [selector, fallback, waitFor]
    minConfidence: 0.9
```

- `allowedOps` names the changes of Pipeline step 5: `selector`, `fallback`, `override`, `waitFor`, `optionalStep`,
  `insertSteps`, `scroll`.
- The number of verification runs is `defaults.verificationRuns` (3), shared with authoring. A heal session's budget
  is the healer's, `agents.healer.budget` (40 turns, $2, 10 min; Q10, D38). The whole file:
  [03 `crampet.yaml`](03-domain-model.md#crampetyaml).

- **Locally (app):** proposals appear in the Heal inbox, which also starts a failed run's heals by its mode and proposes a run's drifted fallbacks. The app applies none on its own, in `auto` too. Accepting one writes the flow file, and the user commits.

A run's heal mode is `--heal`, else `healing.mode`, and the run records it: `--ci` takes `auto` only from `--heal`.
It decides what happens after the run: `off` heals and promotes nothing, `auto` also applies what `autoApply` allows,
once every heal of the run is over, so that one repair doesn't stop the next heal. A proposal that an earlier one of
the same file superseded stays unapplied.

- **CI (`crampet run --ci`, default `--heal propose`):**
  - The job **fails** for the original failure. Healing never turns red into green in the same run.
  - Verified proposals are written to the artifacts dir as `.patch` files (YAML diffs) plus `heal-summary.md`.
  - Exit codes: `0` passed, `1` failures (with or without proposals), `2` environment error.
  - `--heal auto` (opt-in): applies allowed proposals to the working tree and exits `3` ("passed after healing,
    changes pending") so a pipeline can open a PR. A failed run exits `3` only when every flow that failed was seen
    passing with an applied repair, else `1`: a cause that also failed other flows is verified with the first only
    ([ADR-0021](adr/0021-heal-sessions.md)), so its repair is applied and the exit stays `1`. A passing run exits `3`
    when a promoted fallback was applied. A PR bot is a later integration.

## Selector drift as an early warning
When a step passes via a fallback selector, the runner emits a `selectorDrift` warning. Crampet offers a zero-LLM
proposal ("promote fallback to primary"), which is the cheapest heal and is caught before anything fails. It needs no
verification runs, because the flow has just passed with that selector (D87).

- The fallback that passed becomes the selector, and the old selector becomes the last fallback, so a build that
  still has the old one passes too.
- One proposal per flow file, the one that owns the step, which may be a called flow. It passes the same patch checks
  as any repair: a locked step is left out. A patch has at most 5 operations, one per step, so steps past that drift
  again after the first proposal is accepted.
- A step that passed counts even when its flow was retried or failed later.
- None is made for a run with heal mode `off`, or for a flow that has changed since the run.
- Nor for a change a pending proposal already makes, or an identical one that was rejected. Both hold for the same
  flow text: once the file changes, it's asked again.

## Evals
`scripts/heal-evals.sh` runs each fixture variant's flow and heals what fails, each variant 5 times (D87); the
exit of M11 is at least 90% of the proposals right and none on a bug. `crates/engine/tests/e2e/heal_evals.rs` says
which flow each variant runs and what its patch has to change.
- **No hints.** The app is built as the variant, so no flow, argument or path names it; the harness checks the
  session folders for the names.
- **Last green.** The flow first passes on `baseline`, in a copy of the project with its own id.
- A run that measured nothing (device, build, a flow that passed on reproduction) is run again. A drift the flow
  passes without a repair is reported apart.
- An agent that can't answer (a usage limit, an API error) stops the eval: it's neither right nor wrong.

## Phase 2 hooks
- `SuspectedRegression` + repo access → the Code surgeon inspects `git log`/`git diff` since the last green build to
  point at likely culprits.
- Repeated drift on grade C/D/F selectors → propose `accessibilityIdentifier`s in source (in a worktree), then a
  follow-up flow patch that uses them.
- Flows blocked by auth walls → propose the `-crampetTestMode` bypass in the app's debug configuration.
