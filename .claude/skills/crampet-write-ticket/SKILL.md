---
name: crampet-write-ticket
description: Create a new Crampet GitHub issue, or refine an existing one, in the project's ticket format (one sentence, description, acceptance criteria, edge cases, tests to run) and in simple English. Use when asked to write, file, open, create, refine, rewrite or clarify a ticket or issue ("/crampet-write-ticket 362", "make a ticket for this"), and when work turns up a follow-up that needs its own issue. To build what an issue asks for, use crampet-ticket instead.
argument-hint: <issue number to refine | what the new ticket is about>
---

# Write one ticket

A good ticket lets someone who wasn't in the conversation start the work, and know when it's done. An issue number
means refine that issue; anything else is a new one.

## 1. Get the facts

- **Refine:** `gh issue view <N> --comments`. Comments often hold the latest decision.
- **New:** look for a duplicate first, closed issues included: `gh issue list --state all --search "<words>"`. If one
  covers it, offer to refine that one.
- Read the code, and the doc sections and decisions it touches (AGENTS.md, Docs index). Check that what an old ticket
  says is still true: names move and other issues fix things.
- Never invent a number, a cause or a decision. Write a guess as a guess ("Not checked: …").
- Ask the user only what the repo can't answer and what changes the ticket: one question at a time, with the answer
  you'd pick. If they'd rather not decide now, it goes under "Open questions".

## 2. Write it

The title says the outcome or the problem, with the area first: `Driver: replacing a field's text takes 0.6 s longer
than it needs to`. The body has these sections, in this order:

```markdown
## In one sentence
<Who gets what, and why it matters. One sentence, no jargon.>

## Description
<What happens now, then what should happen instead. Measurements and how to reproduce a bug go here.>

## Acceptance criteria
- [ ] <A result someone can see or measure, true or false>

## Edge cases
- <Situation>: <what should happen>

## Tests to run
- **New:** <what each new test proves, and its crate or suite>
- **Existing:** <the suites that must still pass>
- **E2E:** <the simulator test or fixture flow, or "Not needed: <why>">
- **By hand:** <what to look at in the app or the gallery>

## Not in this ticket
- <Work someone could think is included, with its issue number if it has one>

## Open questions
- <The question>. Suggested answer: <…>. <Who decides>

## Links
- <Decisions, ADRs, docs, related issues>
```

The first five sections are always there. If one has nothing to say, give the reason in a line ("None: docs only").
Leave out the last three when they're empty, and the "New", "Existing" or "By hand" line when it doesn't apply.

What makes each section good:

- **Description:** what and why, not a build plan. Put the *how* in only when it's already decided or is a constraint
  ("keep the keyboard wait, it fixed #149"). Name types and behaviours rather than line numbers, which go stale.
- **Acceptance criteria:** outcomes, not tasks. "Replacing text takes under 1.3 s at the median (n=10)", not "Optimise
  `clear`". Three to six; more usually means two tickets. Include the doc to update when a contract, boundary or
  interface changes.
- **Edge cases:** only those this change can really meet. Go through: empty or missing input, cancelled halfway, run
  twice or by two processes at once, slow or failing (timeout, crash, no network), old data on disk, a secret in the
  output, `--ci`, and Linux or Windows. Each one needs an expected result; if nobody knows it, it's an open question.
- **Tests to run:** real names, checked in the repo: a crate (`cargo nextest run -p crampet-<crate>`), a test in
  `crates/*/tests/`, a flow in `fixtures/sample-ios-app/.crampet/flows/`, `scripts/check.sh --parity`. Read the existing tests before you
  ask for a new one: it may be covered already. Always fill in **E2E**, because CI never runs it: device, driver and execution changes need it.

If it needs more than one PR, propose a split: each ticket gives a result that can be checked alone. Suggest the
tickets and their order, and write them after the user agrees.

Some kinds use the sections a little differently:

| Kind | Difference |
|---|---|
| Bug | Description: steps, expected, actual, how often, versions. One criterion says it no longer happens, and a new test fails without the fix |
| Decision | Description: the options and what each costs, with a recommendation. Done when it's recorded in `docs/decisions/` or an ADR |
| Spike | Description: the question to answer. Done when the finding is written down, whatever it is |
| Epic | Acceptance criteria are its exit criteria. The work goes in sub-issues, not in a list in the body |

## 3. Use simple English

Follow ASD-STE100 Simplified Technical English:

- Short sentences: 20 words at most, one idea each. Active voice, present tense.
- Common words: "use", not "leverage"; "start", not "instantiate". No idioms and no jokes.
- One word for one thing, all the way through. Use the terms of the [glossary](../../../docs/01-vision.md#glossary):
  a *flow* is never also a "test case" or a "script".
- Explain a name the first time, if someone new to that crate wouldn't know it.
- Say the thing itself: "the next run fails with `DRIVER_START_FAILED`", not "this impacts reliability".

Then read it as someone who knows Crampet but not this problem. Fix any sentence you'd have to read twice.

## 4. Show it, then publish

Show the title, body, labels and milestone, and wait for a yes; skip this only if the user already said to publish.
For a refine, also list what you **removed**, what you **added** that wasn't in the ticket, and what you **corrected**.
Don't lose a fact, a measurement or a ticked box: move it to the section where it belongs.

Every issue has one milestone and at least one `area:` label (`gh label list`), plus `bug`, `enhancement`, `chore`,
`decision` or `epic`. For a milestone, take the one whose goal it serves ([roadmap](../../../docs/10-roadmap.md)).

For a refine, read the issue again just before the edit, and look at the result before you run anything else: a yes
can come hours after the draft.

```bash
gh issue view <N> --json state,title,body,comments,projectItems
```

- The title, body or comments changed since you drafted: stop, update the draft and show it again.
- It's closed, or its card is in "In progress" or "In review": stop and ask, even if you already have a yes.
- You overwrote a newer version anyway: restore it from the issue's edit history (`userContentEdits` in GitHub's
  GraphQL API) and say so.

Write the body to a file in a temporary folder, one line per paragraph or bullet: GitHub shows each line break in an
issue. Then:

```bash
# refine: title and body; labels and milestone only where they're wrong
gh issue edit <N> --title "<title>" --body-file <file>

# new: GitHub doesn't give it a column, so put it in Backlog
url=$(gh issue create --title "<title>" --body-file <file> --label "enhancement,area:<area>" --milestone "<milestone>")
item=$(gh project item-add 3 --owner peppesapienza --url "$url" --format json --jq .id)
gh project item-edit --id "$item" --project-id PVT_kwHOAJ4-wc4Bm1Ks \
  --field-id PVTSSF_lAHOAJ4-wc4Bm1KszhlciSo --single-select-option-id fdda429a
```

In the body, link to a doc with its full GitHub URL: relative links don't work in an issue.

Link issues with GitHub's own fields, not only in the text: `--blocked-by <N>` and `--parent <N>` when creating,
`--add-blocked-by` and `--parent` when editing. The "Ready" column is the owner's choice: don't move a card there, but
say when a ticket has no open questions or open blockers left.

End with the issue's link and any open questions.

## Example

#362, refined:

```markdown
## In one sentence
Flows that replace the text in a field run 0.6 s faster per step, because the driver clears and types in one go.

## Description
When a step types into a field that already has text, the driver replaces that text. This takes 1.9 s:

| Part | Time |
|---|---|
| Select all (⌘A) | 0.4–0.8 s |
| Delete | ~0.25 s |
| Type the new text | ~0.3 s |
| Wait for the keyboard to stop moving | ~0.5 s |

Select all, delete and type are separate events, and XCTest adds time to each. Try to send them as one event. Not checked: whether XCTest allows this.

Keep the wait for the keyboard. Without it, the next tap can land on a moving button and do nothing (#149).

Low priority: an empty field skips the clearing, and there Crampet is already faster than Maestro and agent-device.

## Acceptance criteria
- [ ] Replacing a field's text takes 1.3 s or less at the median (n=10, quiet Mac)
- [ ] Filling an empty field is not slower than before (1.5 s for the sign-in email, focus included)
- [ ] If one event is not possible, the ticket is closed with the measurements that show it

## Edge cases
- The field ignores select all: the driver deletes one character at a time, as now
- The field is a password field: the old text is fully replaced
- The field loses focus halfway: the step fails with `NOT_FOCUSED`, and no text goes into another field

## Tests to run
- **New:** none. `typing_goes_into_the_target` already replaces text in a plain field and a password field
- **Existing:** `scripts/check.sh`, which builds the driver
- **E2E:** `element_actions`, `typing_goes_into_the_target` and `hide_keyboard` in `ui_driver_e2e`; the `auth/sign-in` flow 20 times, because #149 was rare

## Not in this ticket
- The time a step waits after a scroll or a tap that changes nothing (#359)

## Links
- Found by the [2026-12-16 benchmark](https://github.com/peppesapienza/crampet/blob/main/docs/benchmarks/2026-12-16/README.md), #356
```
