# 04 — Flow format (Crampet Flow IR) — draft v0

A flow is a YAML file at `.crampet/flows/**/<name>.flow.yaml`. It is the contract between the synthesiser
(writes it), the runner (executes it), the healer (patches it) and humans (review it in PRs).

Design goals:
1. **Readable like Maestro.** A Maestro user should understand it at a glance. Command names follow Maestro
   where semantics match (`launchApp`, `tapOn`, `inputText`, `assertVisible`, `scrollUntilVisible`, `runFlow`).
2. **Every step carries its intent.** That is what lets an agent repair *how* a step is done without
   changing *what* it is for.
3. **Selectors are ranked with fallbacks and a quality grade**, so the runner can be robust and phase 2 can
   see selector debt.
4. **Assertions are first-class and lockable.**
5. **Exportable** to Maestro YAML (lossy where noted), never dependent on it. Maestro support is export-only (no import).
6. **Platform-neutral**, with per-platform selector overrides, so Android can be added later without a new format.
7. **Canonical serialisation.** Crampet writes flows with deterministic key order and formatting, so patches produce
   minimal diffs. YAML comments are **not preserved** (Yams can't round-trip them). Put human notes in `note:` fields.

Why our own format instead of Maestro YAML: [ADR-0003](adr/0003-own-flow-ir-maestro-export.md).

## Example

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
      mode: replace
  - id: s3
    intent: Enter the test user's password
    inputText:
      selector: { id: "signIn.password" }
      text: "${secrets.TEST_USER_PASSWORD}"
      mode: replace
  - id: s4
    intent: Submit the form
    tapOn: { selector: { role: button, label: "Continue" } }
    note: "Grade C selector: no accessibilityIdentifier on this button yet"
  - id: s5
    intent: Home is shown after login
    assertVisible: { selector: { id: "tab.home" }, timeoutMs: 15000 }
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
    tapOn: { selector: { role: button, label: "Pay" } }
    note: "SwiftUI tab-bar items can't carry an accessibilityIdentifier; tab.* ids live on each tab's content"
  - id: s3
    intent: Start generating a single-use card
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
    assertVisible: { selector: { id: "suc.cardNumber" }, timeoutMs: 20000 }
    locked: true
```

## Top-level fields

| Field | Required | Notes |
|---|---|---|
| `crampet` | yes | Format version (integer). Parser rejects unknown majors. |
| `id` | yes | Dot-namespaced, stable. Used by `runFlow.ref` and history. Filename is not identity. |
| `name`, `intent` | yes | Human title; overall user-journey intent (the original prompt, refined). |
| `tags`, `env` | no | Selection in `crampet run --tag smoke --env staging`. |
| `preconditions` | no | `launchApp { clearState, arguments, environment }`, `permissions`, `deepLink`, `onFlowStart` / `onFlowComplete` hooks. |
| `platforms` | no | Platforms this flow applies to (default: all targets in `crampet.yaml`). |
| `steps` | yes | Ordered list. |
| `meta` | no | Written by Crampet: `provenance` (authoring session id, heal proposals applied), `verifiedAt`. Humans shouldn't edit. |

## Step fields

Every step has: `id` (stable and unique within the flow; patches target ids, not indices), `intent`, and exactly
one **action**. Optional fields: `optional: true`, `timeoutMs`, `locked: true`, `when: { platform }`, `note`.

Actions (v0 set; extend deliberately):

| Action | Args | Notes |
|---|---|---|
| `launchApp` | `clearState`, `arguments`, `environment` | Mid-flow relaunch |
| `tapOn` / `longPressOn` / `doubleTapOn` | `selector`, `fallbacks` | |
| `inputText` | `selector?`, `text`, `mode: replace\|append` | `replace` clears the field first (driver `clearText` + `typeText`) |
| `eraseText` | `selector?`, `chars?` | |
| `scroll` / `swipe` | `direction`, `selector?` (container) | |
| `scrollUntilVisible` | `selector`, `direction`, `maxScrolls` | |
| `back`, `pressKey`, `hideKeyboard` | | |
| `openLink` | `url` | Deep links |
| `handleAlert` | `accept\|dismiss`, `label?` | System alerts (SpringBoard on iOS, permission controller on Android) |
| `waitFor` | `selector`, `state: visible\|absent`, `timeoutMs` | Never raw sleeps in synthesised flows |
| `assertVisible` / `assertNotVisible` | `selector`, `timeoutMs` | |
| `assertText` | `selector`, `equals\|contains\|matches` | |
| `runFlow` | `ref`, `vars?` | Composition — authoring agent reuses existing flows (e.g. login) |
| `takeScreenshot` | `name` | Explicit evidence |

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
given. Runner tries `selector`, then `fallbacks` in order; **a fallback hit is a pass with a warning** and is
reported as "selector drift" (cheap early signal before a real failure).

Grades are computed, not stored. They feed the UI badge and the phase-2 "selector debt" report.

Selectors never become stored coordinates. At execution time the runner resolves the selector to one element, then the
driver **re-finds that element by identity and acts on it**
(see [05-device-layer §1.1](05-device-layer.md#11-how-an-action-reaches-an-element)). Only `point` selectors tap coordinates.

**Matching runs on the host** (`SelectorMatcher`, in the Execution context) against a normalised `ElementNode` snapshot
from the Device context. It is one implementation, shared by the runner, the healer's verification and future Android
support. `Device` never sees selectors, only exact-match `ElementQuery`s.
The Flows context owns the IR types, `FlowPatch`, the YAML codec + canonical writer and the Maestro exporter.
`id` matches `accessibilityIdentifier` on iOS and `resource-id` / Compose `testTag` on Android. `label` matches
`accessibilityLabel` / `content-desc`.

### Per-platform overrides
Any selector-bearing action may add a `<platform>:` key with a replacement selector (and `<platform>Fallbacks`).
The runner picks the override for the current platform, otherwise the base selector. Steps that only exist on one
platform use `when: { platform: ios }`. The authoring agent can re-synthesise an existing flow's intents on
another platform and fill in the overrides.

## Variables

- `${vars.X}` comes from `env/<name>.yaml` or CLI `--var X=Y`.
- `${secrets.X}` comes from the Keychain or `CRAMPET_SECRET_X`, and is never logged.
- `${run.id}` and `${run.timestamp}` are built-ins for unique data (e.g. `test+${run.id}@example.com`).
- `${platform}` is the current platform.

## Hooks (test data)
`.crampet/hooks/<name>.yaml` declares an HTTP request (method, url, headers, body with variables/secrets) and
optional captures from the JSON response into `${vars.*}`. Hooks run on the host, never on the device, and never through an LLM.
v1 supports HTTP only. Scripts are deliberately excluded.

## Versioning & patches

- A flow's version = content hash of its normalised IR. Results and proposals reference it.
- Heal proposals are RFC 6902 JSON Patches against the IR, addressed by step `id`
  (`/steps/{id=s4}/tapOn/selector`), rendered as YAML diffs in review. The serialiser preserves comments and
  key order to keep diffs minimal.

## Maestro export (lossy points)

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
