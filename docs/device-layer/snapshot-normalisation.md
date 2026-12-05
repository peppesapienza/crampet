# 05 — Device layer: Snapshot normalisation

Part of [05 — Device layer](../05-device-layer.md); read that first for the context.

## 4. Snapshot normalisation → `ElementNode`

Done by each platform adapter (`Normalization/` in `DeviceIOS`) before the tree reaches the `Device` context. The tree
stays faithful (every node, refs `e1…` in pre-order, app first, then system surfaces); pruning is the agent view's job.
On iOS the adapter corrects two roles XCTest reports generically: a button in a tab bar is a `tab`, and a scroll
indicator (an `other`; iOS has no scroll-bar type) is a `scrollBar`, recognised by shape, not its localised label:
labelled, no identifier, no named descendants, at most 32 pt thick, along the trailing/bottom edge of its list or
scroll view and at least half its length.

In the Rust rebuild the work is split in two. What every platform shares (refs in pre-order, the traits, empty
attributes as none) is crampet-driver-client's `normalization.rs`, behind the `SnapshotRules` trait. What a platform
decides (its role table, the tab and scroll-bar corrections, which button goes back, where a node's text is) is that
platform's adapter: `IosRules` in crampet-device-ios's `normalization.rs`, which its launcher hands to `HttpUIDriver`.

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

The agent view is `Snapshot.agentView()` in the `Device` context (so the `observe` tool in AgentTools and the triage and
heal prompts in Agents render the same thing; D5). It returns an `AgentView` value: its `lines` are values (ref, role,
name, attributes, or an offscreen count) that callers can pick or trim, and its `description` is the text sent to the
model. One line per meaningful node, indented by depth:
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
    participant C as Caller<br/>(DeviceSession.observe)
    participant DC as DriverClient<br/>(DeviceIOS)
    participant HS as HTTPServer<br/>(HTTP, SwiftNIO)
    participant R as DriverRouter<br/>(Driver/Server)
    participant SR as SnapshotReader<br/>(drivers/ios)
    participant X as XCTest
    participant N as Normalization<br/>(DeviceIOS)
    participant AV as AgentView<br/>(Device)

    C->>DC: snapshot(of: appID, generation:)
    DC->>DC: send(.snapshot, SnapshotPayload)<br/>URLRequest POST /v1/snapshot + bearer token

    rect rgba(128,128,128,0.12)
    note over HS,X: Simulator process: the XCUITest runner
    DC->>HS: HTTP request (127.0.0.1)
    HS->>HS: NIO decodes the request,<br/>HTTPRequest.init(NIOHTTPServerRequestFull)
    HS->>R: respond(to: request)
    R->>R: authorize, handler(for:)
    R->>R: run(_:with:) decodes SnapshotPayload
    R->>SR: handle(.snapshot) closure, snapshot(payload)
    SR->>X: XCUIApplication.foreground(appId).snapshot()
    X-->>SR: XCUIElementSnapshot tree
    SR->>X: springboard.alerts[i].snapshot()<br/>(only if includeSystemSurfaces: not on a settle's first poll)
    X-->>SR: system alerts
    SR->>SR: RawSnapshot.Node.init(snapshot, maxDepth:) recursive
    SR-->>R: RawSnapshot (app, system, screen, orientation, durationMs)
    R-->>HS: DriverResponse.success(raw).encoded
    HS-->>DC: HTTP response (JSON)
    end

    DC->>DC: decode DriverResponse of RawSnapshot<br/>(failure envelope becomes CrampetError)
    DC->>N: Snapshot(raw, generation:, appID:, takenAt:)
    N->>N: ElementNode.init(raw, enclosing:, numbering:) recursive<br/>refs e1, e2 in pre-order, app then system
    N->>N: Role.init(raw, enclosing:)<br/>table lookup, then tab in tabBar, scrollBar by shape
    N-->>DC: Snapshot (domain: refs, roles, traits, nativeType)
    DC-->>C: Snapshot

    C->>AV: snapshot.agentView(includeOffscreen:)
    AV->>AV: [root].lines(depth:, parent:, in: viewport)
    AV->>AV: ElementNode.lines: presence is shown, hoisted or dropped
    AV->>AV: line(depth:) and attributes
    AV-->>C: AgentView (app and system lists of Line values)
    C->>AV: description
    AV-->>C: String for the model<br/>(Line.description, Attribute.description, quoted/token)
```

### Where each type is built

```mermaid
flowchart LR
    A["XCUIElementSnapshot<br/><i>XCTest</i><br/>app.snapshot()"]
    B["RawSnapshot / RawSnapshot.Node<br/><i>Driver/API, wire format</i><br/>SnapshotReader.swift"]
    C["Snapshot / ElementNode<br/><i>Device, built in DeviceIOS</i><br/>Snapshot+RawSnapshot.swift"]
    D["AgentView / Line<br/><i>Device</i><br/>AgentView.swift, agentView()"]
    E["String<br/><i>sent to the model</i><br/>AgentView.description"]

    A -- "copy every node,<br/>empty to nil" --> B
    B -- "JSON over HTTP" --> B2["RawSnapshot<br/><i>decoded on the host</i><br/>DriverClient.swift"]
    B2 -- "refs, roles, text,<br/>traits" --> C
    C -- "prune: hoist,<br/>drop, offscreen" --> D
    D -- "format and escape" --> E
```
