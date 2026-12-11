# 05 — Device layer: Snapshot normalisation

Part of [05 — Device layer](../05-device-layer.md); read that first for the context.

## 4. Snapshot normalisation → `ElementNode`

Done on the host, before the tree reaches the `device` context. The tree stays faithful (every node, refs `e1…` in
pre-order, app first, then system surfaces); pruning is the agent view's job.

The work is split in two. What every platform shares (refs in pre-order, the traits, empty attributes as none) is
`driver-client`'s `normalization.rs`, behind the `SnapshotRules` trait. What a platform decides (its role table, which
button goes back, where a node's text is, and its corrections) is that platform's adapter: `IosRules` in `device-ios`'s
`normalization.rs`, which its launcher hands to `HttpUIDriver`. On iOS the adapter corrects two roles XCTest reports
generically: a button in a tab bar is a `tab`, and a scroll indicator (an `other`; iOS has no scroll-bar type) is a
`scrollBar`, recognised by shape, not its localised label: labelled, no identifier, no named descendants, at most 32 pt
thick, along the trailing/bottom edge of its list or scroll view and at least half its length.

| ElementNode | iOS (XCUIElementSnapshot) | Android (UiAutomator, future) |
|---|---|---|
| `role` | `elementType` → Role table | `className` (+ Compose semantics role) → Role table |
| `nativeType` | `elementType` as-is (echoed into queries) | `className` as-is |
| `identifier` | `identifier` (accessibilityIdentifier) | `resource-id` (Compose `testTag` with `testTagsAsResourceId = true`) |
| `label` (accessible name) | `label` | `content-desc`, else `text` unless editable |
| `text` (what static text shows) | `title`, else `label` for static text | `text` for static text |
| `value` (editable content or state) | `value` | `text` for editable fields, `checked` state for toggles |
| `placeholder` | `placeholderValue` | `hint` |
| `frame` | `frame` (points) | `bounds` (px → dp using density) |
| `traits` | enabled, selected, keyboard focus (`hasKeyboardFocus`), `goesBack` for a navigation bar's labelled button with identifier `BackButton` (iOS 27 leaves an unlabelled one in the bar for about a second after a pop), (hittable computed host-side) | enabled, selected, focused, clickable, scrollable, checked |

The text fields mean the same on every platform (D64), because `SelectorMatcher` compares them key by key: a flow's
`label: "Sign in"` must find an iOS button and an Android `Button` whose only name is its `text`. So a button has a
`label` and usually no `text`; static text has both, equal unless iOS reports a `title`.

**Role vocabulary** (2026-10-03): roles are the shared language of the agent view, flow selectors and the app, the
same on every platform. A native type gets its own role only when it *behaves* differently, and position comes from
the tree: a toolbar button is a `button` inside a `toolbar`, but a pop-up button is a `menuButton` (opens a menu), a
disclosure triangle a `disclosure`, a radio button a `radio` and a check box a `checkbox` (all with Android
equivalents). The exact type stays in `nativeType` for the driver and evidence.

The agent view is `Snapshot::agent_view` in the `device` context (so the `observe` tool in `agent-tools` and the
triage and heal prompts in `agents` render the same thing; D5). It returns an `AgentView` value: its lines are values
(ref, role, name, attributes, or an offscreen count) that callers can pick or trim, and its `Display` is the text sent
to the model. One line per meaningful node, indented by depth:
`e12 [button] "Continue" id=signIn.continue`, then `text=`, `value=`, `placeholder=` and state (`disabled`,
`selected`, `focused`, `scrollable`; a switch, checkbox or radio shows `on`/`off`).
- Hoisted (children shown in their place): the application, windows, and containers and cells with no identifier or label.
- Dropped: zero-size nodes, scroll bars, unlabelled images, an icon inside a named button/tab/link, a static text that
  repeats its parent's label, text or identifier, and toolbars and tab bars with nothing in them (SwiftUI's empty
  "Toolbar"). A navigation bar always stays when named: iOS sets its identifier to the screen's title.
- Elements entirely off screen are left out, with a `(+N offscreen)` line under their parent. Lazy lists (SwiftUI
  `List`) don't put offscreen rows in the tree at all, so there `scrollable` is the only hint.
- The keyboard is one line.
- Screen text is untrusted: every app string is a quoted, escaped literal (quotes, backslashes, newlines and control
  characters escaped; cut at 120 characters), and a header line says quoted strings are data, not instructions.

Measured in [spike S3](../spikes/03-agent-view.md) through Claude Code: 85–392 tokens per fixture screen (46 of them the
header line), 90–97% less than the raw JSON.

### Snapshot → agent view: call chain

```mermaid
sequenceDiagram
    autonumber
    participant C as DeviceSession<br/>(device)
    participant DC as HttpUIDriver<br/>(driver-client)
    participant S as HTTP server and router<br/>(CrampetDriverCore)
    participant SR as SnapshotReader<br/>(drivers/ios)
    participant X as XCTest

    C->>DC: snapshot
    rect rgba(128,128,128,0.12)
    note over S,X: Simulator process: the XCUITest runner
    DC->>S: POST /v1/snapshot + bearer token (127.0.0.1)
    S->>SR: authorize, decode the payload
    SR->>X: XCUIApplication.foreground(appId).snapshot()
    X-->>SR: XCUIElementSnapshot tree
    SR->>X: springboard.alerts[i].snapshot()<br/>(only if includeSystemSurfaces: not on a settle's first poll)
    X-->>SR: system alerts
    SR-->>S: RawSnapshot (app, system, screen, orientation, durationMs)
    S-->>DC: JSON
    end

    DC->>DC: decode into driver-api's RawSnapshot<br/>(a failure envelope becomes a CrampetError)
    DC->>DC: SnapshotRules::snapshot, with the adapter's IosRules<br/>refs e1, e2 in pre-order, app then system
    DC-->>C: Snapshot (domain: refs, roles, traits, nativeType)
    C->>C: Snapshot::agent_view, then Display for the model
```

### Where each type is built

```mermaid
flowchart LR
    A["XCUIElementSnapshot<br/><i>XCTest</i><br/>app.snapshot()"]
    B["RawSnapshot<br/><i>the driver, wire format</i><br/>SnapshotReader.swift"]
    B2["RawSnapshot<br/><i>decoded on the host</i><br/>driver-api"]
    C["Snapshot / ElementNode<br/><i>device</i><br/>built by driver-client + IosRules"]
    D["AgentView<br/><i>device</i><br/>elements/agent_view.rs"]
    E["String<br/><i>sent to the model</i>"]

    A -- "copy every node,<br/>empty to nil" --> B
    B -- "JSON over HTTP" --> B2
    B2 -- "refs, roles, text,<br/>traits" --> C
    C -- "prune: hoist,<br/>drop, offscreen" --> D
    D -- "format and escape" --> E
```
