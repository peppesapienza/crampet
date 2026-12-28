# 04 — Flow format (Crampet Flow IR) — draft v0

> **Map** (read a section, not the file)
> - Example flow, top-level and step fields
> - Waiting (D14), interruptions (D15), selectors and per-platform overrides, variables, environments (D40, D41), hooks
> - Parsing and versioning (D17), the project's flows, canonical form, versioning and patches
> - Maestro export (lossy points), open items for v1

Owner decisions of 2026-10-05 (D13–D17) settle M1's action set, waiting, interruptions, selector matching and
strictness; see the sections below.

A flow is a YAML file at `.crampet/flows/**/<name>.flow.yaml`. It is the contract between the synthesiser
(writes it), the runner (executes it), the healer (patches it) and humans (review it in PRs).

Design goals:
1. **Readable like Maestro.** A Maestro user should understand it at a glance. Command names follow Maestro
   where semantics match (`launchApp`, `tapOn`, `inputText`, `assertVisible`, `scrollUntilVisible`, `runFlow`).
2. **Every step carries its intent.** That is what lets an agent repair *how* a step is done without
   changing *what* it is for. An intent is prose: it names a field ("Type into “Password”"), never a
   `${vars.…}` or `${secrets.…}` placeholder, which belongs only in the step's `text`.
3. **Selectors are ranked with fallbacks and a quality grade**, so the runner can be robust and phase 2 can
   see selector debt.
4. **Assertions are first-class and lockable.**
5. **Exportable** to Maestro YAML (lossy where noted), never dependent on it. Maestro support is export-only (no import).
6. **Platform-neutral**, with per-platform selector overrides, so Android can be added later without a new format.
7. **Canonical serialisation.** Crampet writes flows with deterministic key order and formatting, so patches produce
   minimal diffs. YAML comments are **not preserved** (the canonical writer rewrites the whole file). Put human notes in `note:` fields.

Why our own format instead of Maestro YAML: [ADR-0003](adr/0003-own-flow-ir-maestro-export.md).

In code: the `flows` crate (`Flow::parse` reads, `Flow::yaml` writes canonically); a project's flows as a set are a
`FlowLibrary`, loaded and saved through the `FlowRepository` port (see [The project's flows](#the-projects-flows)).

## Example

These show the whole v0 format; M1 reads its core (✓ in the actions table) and refuses the rest with "isn't
supported yet". Complete M1 flows, in canonical form, are the fixture's
[`.crampet/flows/`](../fixtures/sample-ios-app/.crampet/flows/): between them they use every M1 action
([list](../fixtures/sample-ios-app/README.md#flows)), starting with spike S5's journey,
[`auth/sign-in-open-settings.flow.yaml`](../fixtures/sample-ios-app/.crampet/flows/auth/sign-in-open-settings.flow.yaml).

```yaml
# .crampet/flows/auth/login.flow.yaml
crampet: 0                     # format version
id: auth.login
name: Log in with test user
intent: Log in with the standard test user and land on the Home tab
tags: [smoke, auth]
env: [staging]
preconditions:
  launchApp: { clearState: true, arguments: ["-crampetTestMode"] }   # app-side OTP bypass (debug builds)
  permissions: { notifications: deny }
  onFlowStart: [{ hook: reset-test-user }]                            # .crampet/hooks/reset-test-user.yaml
steps:
  - id: s1
    intent: Open the sign-in screen
    tapOn:
      selector: { id: "welcome.signIn" }
      fallbacks: [{ role: button, label: "Sign in" }]
  - id: s2
    intent: Enter the test user's email
    inputText:
      selector: { id: "signIn.email" }
      text: "${vars.TEST_USER_EMAIL}"
  - id: s3
    intent: Enter the test user's password
    inputText:
      selector: { id: "signIn.password" }
      text: "${secrets.TEST_USER_PASSWORD}"
  - id: s4
    intent: Submit the form
    tapOn: { selector: { role: button, label: "Continue" } }
    note: "Grade C selector: no accessibilityIdentifier on this button yet"
  - id: s5
    intent: Home is shown after login
    assertVisible: { selector: { id: "tab.home" } }
    timeoutMs: 15000
    locked: true
```

```yaml
# .crampet/flows/pay/single-use-card.flow.yaml
crampet: 0
id: pay.single-use-card
name: Generate a single-use card
intent: Log in, go to the Pay tab and generate a single-use card
tags: [pay]
env: [staging]
steps:
  - id: s1
    intent: Be logged in
    runFlow: { ref: auth.login }
  - id: s2
    intent: Open the Pay tab
    tapOn: { selector: { role: tab, label: "Pay" } }
    note: "A tab-bar item's identifier is its SF Symbol's name; tab.* ids live on each tab's content"
  - id: s3
    intent: Find the single-use card row
    scrollUntilVisible: { selector: { label: "Single-use card" }, direction: down }
  - id: s4
    intent: Start generating a single-use card
    tapOn: { selector: { label: "Single-use card" } }
  - id: s5
    intent: Dismiss the one-time explainer if it appears
    tapOn: { selector: { role: button, label: "Got it" } }
    optional: true
  - id: s6
    intent: Confirm generation
    tapOn:
      selector: { id: "suc.generate" }
      android: { id: "com.example.app:id/generate" }    # per-platform override (future)
  - id: s7
    intent: A new single-use card with a masked number is displayed
    assertVisible: { selector: { id: "suc.cardNumber" } }
    timeoutMs: 20000
    locked: true
```

## Top-level fields

| Field | Required | Notes |
|---|---|---|
| `crampet` | yes | Format version (integer). Parser rejects unknown majors. `0` is unstable: it may change between Crampet releases until `1` (D17). |
| `id` | yes | Dot-namespaced, stable. Used by `runFlow.ref` and history. Filename is not identity. |
| `name`, `intent` | yes | Human title; overall user-journey intent (the original prompt, refined). |
| `tags`, `env` | no | Selection in `crampet run --tag smoke --env staging`. `env` lists the environments the flow runs in; none means any ([Environments](#environments-d40-d41)). |
| `preconditions` | no | `launchApp { clearState, arguments, environment }`, `permissions` (`{ camera: allow, notifications: deny, photos: reset }`; `reset` means the app asks on first use), `systemPrompts: prevent \| show` (D28), `deepLink`, `onFlowStart` / `onFlowComplete` hooks. M1: `launchApp`, `permissions` and `systemPrompts`. |
| `platforms` | no | Platforms this flow applies to (default: all targets in `crampet.yaml`). M1: refused as coming later. |
| `steps` | yes | Ordered list. |
| `meta` | no | Written by Crampet: `provenance` (authoring session id, heal proposals applied), `verifiedAt`. Humans shouldn't edit. M1: refused as coming later. |

## Step fields

Every step has: `id` (stable and unique within the flow; patches target ids, not indices), `intent`, and exactly
one **action**. Optional fields: `optional: true`, `timeoutMs`, `locked: true`, `when: { platform }`, `note`.
M1 supports `optional`, `timeoutMs`, `locked` and `note`; `when` comes with per-platform overrides.
- `timeoutMs` is a step field (never inside the action), and only on steps that wait: `tapOn`, `inputText` with a
  selector, `waitFor`, the assertions and `handleAlert`.
- An assertion can't be `optional` (it would never fail; use `waitFor`), and a `locked` step can't be `optional`.

### Waiting (D14)
Every selector step waits for its element implicitly; flows never sleep.
- The runner polls snapshots until the selector (or a fallback) matches **exactly one** element, then acts. The
  default timeout is `defaults.timeoutMs` in `crampet.yaml` (10 s unless set); a step's `timeoutMs` overrides it.
- Still missing at the deadline → `TARGET_NOT_FOUND`; still more than one match → `AMBIGUOUS_SELECTOR`.
- An action ends on the first snapshot that differs from the screen before it (or after 3 s), not when the screen is
  quiet as for the agents' tools (D9); that snapshot is not settled (#245). The next step's wait starts on it while it's
  under 300 ms old: an element found there needs no new snapshot, while anything else (a miss, an absence) is read off
  new ones.
- After such an action, a step needs its target stable, whether it acts on it or asserts it's there: the same element
  matched at the same frame on two snapshots in a row, so neither a tap nor a passing assertion lands on the outgoing
  screen's element mid-transition. The not-settled snapshot above may be the first sighting, never the confirmation; a settled recent
  one (after a wait or an assertion) is enough alone. A target that never holds still fails the step with
  `TARGET_NOT_FOUND`.
- Other checks after such an action hold on two new snapshots in a row: an absence (`assertNotVisible`, `waitFor {
  state: absent }`), so what isn't in yet doesn't pass it, and `assertText`, so the outgoing screen's text doesn't.
  Steps that read one screen (`scrollUntilVisible`, a `point` tap, `inputText` without a selector) first wait for
  two snapshots to agree, up to 3 s or the step's timeout (#264). A selector-drift warning comes from the match the step used.
- `assertVisible` waits up to its timeout for the element; `assertNotVisible` and `waitFor { state: absent }` wait for
  it to go. `waitFor` is for waits not followed by an action on the same element (a spinner going away).
- An `optional` step that times out is skipped, not failed, and reported as skipped.

### Interruptions (D15)
OS interruptions that aren't part of the journey are handled by the runner, not written into flows.
- **The OS's own prompts are prevented, not answered** (D28). `preconditions: { systemPrompts: prevent }` is the
  default for a top-level flow; on iOS it switches password AutoFill off, so the "Save Password?" sheet never shows.
  A flow that means to deal with such a prompt says `systemPrompts: show` and answers it with `handleAlert` steps.
  A called flow that doesn't say keeps its caller's choice.
- A project's own interruptions (an app's rating prompt, say) go in `crampet.yaml` under `interruptions:`, matched by
  title and buttons, exactly, in the device's language. The language is pinned (D29, default `en_US`), so those titles
  stay valid.
- The runner checks for them **only while a step is waiting** for an element that isn't there yet. Each one it
  handles is recorded in the run result with the step it interrupted; nothing is handled silently.
  - A prompt is a system surface, or an `alert` or `sheet` in the app's tree. iOS 27 puts "Save Password?" in the
    app's tree as a `sheet`, and the app's other elements leave the tree while it shows (measured 2026-10-12).
  - An element a prompt covers isn't there yet: under a system prompt, or outside the app's alert or sheet.
- An alert that isn't on the list fails the waiting step (with the alert in the evidence); the runner doesn't guess.
- Prompts race with actions: a prompt can show a moment after the screen that caused it goes ("Save Password?",
  when shown, comes about a second after the sign-in screen), so it can land on the next tap. Within the step's timeout the runner therefore
  - finds the element again and retries when the driver refuses to act (the element moved, went or is covered;
    [05 §1.1](device-layer/interfaces.md#11-how-an-action-reaches-an-element), step 4);
  - answers a known interruption that showed during an action and, if the screen is then exactly as it was before
    the action, does the action again: the prompt swallowed it. An action that changed anything is never repeated.
- Alerts that belong to the journey (the app's own confirmations, a prompt the flow means to answer) are explicit
  `handleAlert` steps. Permissions go in `preconditions.permissions` (granted before launch with simctl), so their
  prompts don't appear.

Actions (v0 set; extend deliberately). **M1 implements the core set (✓)**: the parser, writer and runner support
only these, so a file never holds a key the runner can't execute. The others are added later, each parser and runner
together (D13).

| Action | Args | Notes |
|---|---|---|
| `launchApp` ✓ | `clearState`, `arguments`, `environment` | Mid-flow relaunch; `launchApp: {}` with no arguments |
| `tapOn` ✓ / `longPressOn` / `doubleTapOn` | `selector`, `fallbacks` | |
| `inputText` ✓ | `selector?`, `fallbacks?`, `text`, `mode: replace\|append` | `replace` (the default) clears the field first (one driver act, `typeText { text, replace: true }`, which checks the field is empty before typing); without `selector`, types into the focused field |
| `eraseText` | `selector?`, `chars?` | |
| `scroll` / `swipe` | `direction`, `selector?` (container) | |
| `scrollUntilVisible` ✓ | `selector`, `fallbacks?`, `direction` (`down`), `maxScrolls` (10) | Bounded by `maxScrolls`, not a timeout |
| `hideKeyboard` ✓, `back`, `pressKey` | | `hideKeyboard: {}` |
| `openLink` | `url` | Deep links |
| `handleAlert` ✓ | `action: accept\|dismiss\|tap`, `button` (with `tap`) | An alert that's part of the journey: the app's own, or a system prompt the flow means to answer. OS noise is handled by the runner instead (see Interruptions) |
| `waitFor` ✓ | `selector`, `state: visible\|absent` (`visible`) | Never raw sleeps in synthesised flows |
| `assertVisible` ✓ / `assertNotVisible` ✓ | `selector` | |
| `assertText` ✓ | `selector`, one of `equals\|contains\|matches` | |
| `runFlow` ✓ | `ref`, `vars?` | Composition — authoring agent reuses existing flows (e.g. login) |
| `takeScreenshot` | `name` | Explicit evidence |

`fallbacks` go only on actions that act (`tapOn`, `inputText`, `scrollUntilVisible`): an assertion checks one
specific element.

## Selectors

```yaml
selector: { id: "signIn.email" }                         # grade A — accessibilityIdentifier
selector: { role: button, label: "Continue" }            # grade B/C — label (+ role) — localisation-sensitive
selector: { text: "Single-use card", childOf: { id: "pay.list" } }   # grade C — text scoped by ancestor
selector: { role: cell, index: 2, childOf: { id: "pay.list" } }      # grade D — positional
selector: { point: { x: 0.5, y: 0.82 } }                 # grade F: normalised coordinates; synthesiser avoids; flagged
```

Keys: `id`, `label`, `text`, `value`, `role`, `index`, relational `childOf` / `containsChild` / `below` /
`above`. Resolution: all keys must match; if multiple matches → error `AMBIGUOUS_SELECTOR` unless `index`
given. An element nested in its twin (same role, identifier and label: SwiftUI's alert buttons on iOS 27) counts once.
So does a static text without an identifier that only repeats its parent's name (a `NavigationLink` row's title), when
the selector matches the parent too: `{ label: "Single-use card" }` is the row's button, as the agent view shows it,
while `{ role: staticText, label: "Single-use card" }` still finds the text (D21). An `index` counts them once too.
Only the app's elements are searched, never system surfaces (alerts there are `handleAlert` steps or interruptions).

Relations are judged against **any** element their own selector matches (D24): `{ label: "Edit", childOf: { role: cell } }`
finds the Edit button in whichever cell has one, and is ambiguous only if several cells do. `childOf` and
`containsChild` work at any depth; `below` and `above` mean entirely below or above (no vertical overlap).

**String keys match exactly** (D16): case-sensitive, after trimming, collapsing whitespace and Unicode (NFC)
normalisation on both sides. A selector opts into looser matching per key, and is **graded one step lower** for it:

```yaml
selector: { label: { contains: "single-use" } }           # substring, case-sensitive
selector: { text: { matches: "^Card ending \d{4}$" } }    # regular expression, whole string
```

The synthesiser writes `contains`/`matches` only when the trace showed that element's text changing (counts, dates,
names), never to paper over a copy change: copy changes should fail the selector or hit a fallback, which is the
drift signal healing relies on. Runner tries `selector`, then `fallbacks` in order; **a fallback hit is a pass with a warning** and is
reported as "selector drift" (cheap early signal before a real failure).

Grades: `id` A; `role` + `label` B; `label` or `text` alone C; `index` D; `point` F; `contains`/`matches` lower the
selector's grade by one. Grades are computed, not stored. They feed the UI badge and the phase-2 "selector debt" report.

Selectors never become stored coordinates. At execution time the runner resolves the selector to one element, then the
driver **re-finds that element by identity and acts on it**
(see [05-device-layer §1.1](device-layer/interfaces.md#11-how-an-action-reaches-an-element)). Only `point` selectors tap coordinates.

**Matching runs on the host** (`SelectorMatcher`, in the Execution context) against a normalised `ElementNode` snapshot
from the Device context. It is one implementation, shared by the runner, the healer's verification and future Android
support. `Device` never sees selectors, only exact-match `ElementQuery`s.
The Flows context owns the IR types, `FlowPatch`, the YAML codec + canonical writer and, once built (M13), the Maestro exporter.
`id` matches `accessibilityIdentifier` on iOS and `resource-id` / Compose `testTag` on Android. `label` matches
`accessibilityLabel` / `content-desc`.

### Per-platform overrides
Any selector-bearing action may add a `<platform>:` key with a replacement selector (and `<platform>Fallbacks`).
The runner picks the override for the current platform, otherwise the base selector. Steps that only exist on one
platform use `when: { platform: ios }`. The authoring agent can re-synthesise an existing flow's intents on
another platform and fill in the overrides.

## Variables

- `${vars.X}` comes from CLI `--var X=Y`, else the env var `X`, else the run's environment file
  `.crampet/env/<name>.env`, for a name the environment declares under `vars:`; in a called flow, also from its
  `runFlow` step's `vars`. A run checks that every one its flows use has a value before it starts
  ([Environments](#environments-d40-d41)).
- `${secrets.X}` comes from the env var `SECRET_X`, else `SECRET_X=…` in the run's environment file (D39, D40), and is
  never logged.
- `${run.id}` and `${run.timestamp}` are built-ins for unique data (e.g. `test+${run.id}@example.com`).
- `${platform}` is the current platform.
- `$$` is a literal `$`; a `$` not followed by `{` or `$` needs no escaping (`$4.99`). Any other `${…}` is an error
  when the flow is read.
- Secrets go only where Crampet never logs or matches them: `inputText.text` and `launchApp.environment`. A secret
  in a selector, an assertion, a launch argument or a `runFlow` var is refused.

## Environments (D40, D41)

An environment (`staging`, `local`) is a backend and the test data that goes with it. `crampet.yaml` declares each one
with the names its flows read, never the values (D35):

```yaml
environments:
  staging:
    vars: [TEST_USER_EMAIL, API_HOST]   # ${vars.…}
    secrets: [TEST_USER_PASSWORD]       # ${secrets.…}
```

The values come from the env vars a pipeline injects, or locally from the environment's file. Both use the same
names: `NAME` for a variable, `SECRET_NAME` for a secret.

```sh
# .crampet/env/staging.env (gitignored), or the same lines as a pipeline's env vars
TEST_USER_EMAIL=qa@example.com
API_HOST=staging.example.com
SECRET_TEST_USER_PASSWORD=…
```

- **The file** (`EnvironmentFile`, in the `secrets` adapter) is dotenv: `NAME=value` lines, `#` comments, values
  bare or quoted, all text. Every entry must be one the environment declares (a variable under `vars:`, `SECRET_` and
  a secret under `secrets:`), else `CONFIG_INVALID` naming the line by number, never its text. It's gitignored
  (`env/*.env` in `.crampet/.gitignore`) and written owner-only; `crampet env import <file> --env <name>` merges a
  dotenv file into it. A declared environment needn't have one.
- **Lookup**: a variable from `--var`, then the env var `NAME`, then the file; only a declared variable is read from
  the env or the file, so a flow can't read the runner's other env vars (a CI token) into logs. A secret from the env
  var `SECRET_NAME` (the prefix is its allow-list), then the file. An empty value is unset.
- **What Crampet starts gets no `SECRET_*` env var** (`xcodebuild`, `simctl`, `claude`): Xcode writes its environment
  into its build records. A build phase that needs a secret reads it under another name. Records from before
  2026-12-27 can hold values passed this way: delete the store's `builds/` folder, which the next build makes again.
- **No `xcodebuild` gets `ANTHROPIC_API_KEY` or `AWS_BEARER_TOKEN_BEDROCK`** either. The other AWS variables
  (`AWS_ACCESS_KEY_ID`, `AWS_SECRET_ACCESS_KEY`, `AWS_SESSION_TOKEN`, …) do reach the app's build, as a build phase
  may need them, so they can end up in Xcode's build records under the store's `builds/` folder. Records from before
  2026-12-28 can hold the two keys: delete that folder too.
- A name can't be both a variable and a secret, and every name is `[A-Za-z_][A-Za-z0-9_]*` (`CONFIG_INVALID`).
- **Selecting one**: `crampet run --env <name>` must name an environment `crampet.yaml` declares
  (`ProjectConfig::environment`; otherwise `INVALID_ARGS` listing them). An environment's name is letters,
  digits, `-` and `_`. **Without `--env` the run has no environment**: its variables are only the `--var`s, its
  secrets only the `SECRET_<NAME>` env vars.
- **A flow's `env`** restricts it to those environments; no `env` means any. A run without an environment runs only
  the flows that name none. **The restriction is transitive**: a flow can't run where a flow it calls can't, so a flow
  that calls `auth.login` (`env: [staging]`) is staging-only too (`FlowLibrary::restriction`).
- **Selection** (`FlowLibrary::selecting`) leaves out the flows that can't run in the run's
  environment: picked by tag or as every flow, they're **skipped** and reported with the reason
  (`it calls auth.login, which runs only in staging`); named with `--flow`, they're an `INVALID_ARGS` error, since
  they were asked for.
- **Before the run starts**, `Variables::check` (`execution`) checks that every `${vars.X}` the selected flows and
  the flows they call use has a value: from `--var`, an env var or the environment's file, or in a called flow from its
  `runFlow` step's `vars`. Otherwise it's `INVALID_ARGS` naming each variable and the flows and steps that use it
  (`No value for ${vars.TEST_USER_EMAIL} (auth.login step s2)`). Secrets are only fetched when a step types one
  (`SECRET_NOT_FOUND` names the secret and where to set it), and never logged.

## Hooks (test data)
`.crampet/hooks/<name>.yaml` declares an HTTP request (method, url, headers, body with variables/secrets) and
optional captures from the JSON response into `${vars.*}`. Hooks run on the host, never on the device, and never through an LLM.
v1 supports HTTP only. Scripts are deliberately excluded.

## Parsing & versioning (D17)
- **Strict.** Unknown keys, unknown actions, a step with zero or two actions, duplicate step ids and a missing
  `intent` are errors, reported with the file, line and step id. Leniency would lose data: the canonical writer
  rewrites the whole file (heals, re-synthesis) and would drop anything it doesn't model.
- **Read by the schema.** A value is read as the kind its key expects, so `yes` is the text "yes" where text is
  expected. Flags are `true` or `false` only; whole numbers are YAML integers.
- **Each IR type reads itself** from the `yaml` crate's node tree, which gives an error its file, line, column and
  step id; the same crate reads `crampet.yaml` ([ADR-0013](adr/0013-shared-yaml-module.md)).
- **`crampet: 0` is unstable**: the format may change between Crampet releases, and an older file may need editing.
  From `1` on, breaking changes bump the major, and Crampet upgrades older files through the canonical writer.

## The project's flows

A project's flows are every `*.flow.yaml` file under `.crampet/flows/`, at any depth. In code, the `FlowRepository`
port (`flows`) loads them as a `FlowLibrary` and saves one; `FlowFiles` (`persistence`) implements it on disk.
- **A flow's identity is its `id`, not its file** (D31). A file can be anywhere; moving it changes nothing. A new flow
  is saved at the path its id implies (`auth.login` → `auth/login.flow.yaml`, `FlowFilePath::file_path`), an existing one over
  its own file. Saving refuses when that path holds another flow.
- **They're loaded and checked as a set** (D32). Loading fails with `FLOW_INVALID` when any file doesn't read (with its
  file, line and step id), two files have the same id, or a `runFlow` calls an id no flow has (with the file, line
  and step of the call). Every problem is in the one error, so a CI run lists them all. Saving checks the set with the
  new flow first, and writes nothing if it doesn't hold.
- **A run uses the library it loaded**: `FlowLibrary` is the runner's `FlowSource`, so the flows a run calls don't change
  under it.
- **Selection** (`crampet run --flow … --tag … --env …`, `FlowLibrary::selecting`): the flows
  whose id is one of the `--flow`s or that have one of the `--tag`s, in id order; every flow when neither is given. An
  id or a tag no flow has is `INVALID_ARGS`, so a typo can't quietly run fewer flows. Flows that can't run in the
  run's environment are then left out ([Environments](#environments-d40-d41)).
- **Assertion coverage is linted, not enforced** (D70, `Flow::coverage_warnings`): a flow with nothing asserted after its
  last action, or a long run of actions with no assertion between them, reads, runs and saves, with a warning in the
  draft's review and at the start of each run that selects it or a flow that calls it.

## Canonical form
`flow.yaml` writes every flow the same way, so reading a file and writing it back changes nothing once it's canonical,
and a heal's diff shows only what changed:
- Keys in the order of this document's tables; defaults left out (`optional: false`, `mode: replace`,
  `direction: down`, `maxScrolls: 10`, `state: visible`, `clearState: false`).
- Block mappings down to each action's arguments; selectors, lists and small mappings in flow style on one line
  (`selector: { role: button, label: "Continue" }`); a relation's keys in the order `childOf`, `containsChild`,
  `below`, `above`.
- Values from the app or the user (selector strings, typed text, launch arguments, alert buttons) are always
  double-quoted; names (ids, intents, notes, tags) are plain unless YAML would misread them (`"yes"`,
  `"Grade B: …"`).

## Versioning & patches

- Flows have no computed version (D23). Two flows are the same version when their canonical text (`flow.yaml`) is
  equal, so layout never makes a new version and every content change does. A heal proposal keeps its base flow's
  canonical text and is `superseded` when the current flow's differs. A run result points to the snapshots of its
  flow and of every flow it called, each a canonical text `Persistence` stores once (D37).
- Heal proposals and authoring review edits are a `FlowPatch`: an RFC 6902 JSON Patch over the flow file's data,
  so paths use the file's keys, with steps addressed by `id`. Review shows it as a diff of canonical texts
  (`FlowDiff`). The canonical writer keeps key order and formatting fixed, so diffs stay minimal. Comments aren't
  preserved (O4); notes go in `note:`.

```json
[
  { "op": "move", "from": "/steps/{id=s1}/tapOn/fallbacks/0", "path": "/steps/{id=s1}/tapOn/selector" },
  { "op": "remove", "path": "/steps/{id=s1}/tapOn/fallbacks" },
  { "op": "add", "path": "/steps/{id=s5}",
    "value": { "id": "s4b", "intent": "Wait for home", "waitFor": { "selector": { "id": "home.title" } } } }
]
```

- **Paths** are JSON Pointers (RFC 6901). A step is `{id=…}` and never an index (`/steps/0` is refused), so a
  patch keeps meaning what it says if steps move. Other lists take an index or `-` (`…/fallbacks/0`).
  `add` and `move` to `/steps/{id=s5}` insert *before* s5, as RFC's array index does; `/steps/-` appends.
- **Ops:** all six, `add`, `remove`, `replace`, `move`, `copy` and `test`. `test` compares numbers by value.
- **Applying** (`FlowPatch::applied`) runs the ops in order, all or none. The result is then read as strictly
  as a flow file, by the same decoding code. So a patch can't produce what a file couldn't say: an empty
  `fallbacks`, a number written as text, an optional locked step. Errors are `FLOW_INVALID`:
  - an op that doesn't apply is named with its position: `Patch operation 2 (remove /steps/{id=s9}): No step has
    the id s9`;
  - a result that doesn't read is located by pointer: ``patched flow at /steps/{id=s4}/tapOn: `selector` is
    missing``.
- **Values** are the file's data as JSON (the `yaml` crate's `Value`). Text stays text: `"500"` for
  `timeoutMs` is an error, as it is in a file.
- **No version in the patch** (D23). Whoever keeps a patch keeps its base flow's canonical text, and the patch is
  stale once the current flow's `yaml` differs from it. A proposal's diff is a `FlowDiff` of the base
  text and the patched flow's `yaml`. `unified` spells it as a `git apply`-able unified diff, which is
  how CI writes a proposal's `.patch` file.
- What a heal may change (no weakening `locked` or assertion steps, size limits) is Healing's rule, not the patch's
  ([07 Pipeline](07-healing.md#pipeline)), and what an authoring review may change is Authoring's (`ReviewPatch`,
  [06 §1](06-agents.md#the-synthesiser-pass)). To check it, an op's `path` and `from` are `Pointer`s that name their
  `step` and their `tokens_in_step`.

## Maestro export (lossy points)

Not built yet (M13): the mapping the exporter will follow.

| IR | Maestro |
|---|---|
| `tapOn { id }` | `tapOn: { id: ... }` |
| `tapOn { label }` / `{ text }` | `tapOn: { text: ... }` (warning: broader matching) |
| `inputText mode: replace` | `tapOn` + `eraseText` + `inputText` |
| `fallbacks`, platform overrides | first selector for the chosen platform only (warning) |
| `intent` | `label:` on the command |
| `locked`, `note`, `meta` | dropped (warning) |
| `${secrets.X}` / `${vars.X}` | `${X}` (pass with `-e`) |
| hooks | dropped (warning); document equivalent `runScript` manually |

`crampet export --maestro --platform ios <flow>`. The exporter is strict: unsupported constructs fail with the step
id and are never silently dropped. Warnings are printed for lossy mappings. An agent-device `.ad` exporter can be added
if there is demand.

## Open items for v1 of the format
- Conditionals beyond `optional` (e.g. `if visible then …`) — keep out until a real flow needs it.
- Loops — out.
- Custom JS: out. Use HTTP hooks for data setup.
- Maestro import: out (decision Q4).
