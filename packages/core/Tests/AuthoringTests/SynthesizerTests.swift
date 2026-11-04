import CrampetAuthoring
import CrampetDevice
import CrampetFlows
import CrampetPrimitives
import Foundation
import Testing

/// Golden tests: a fixed trace becomes this flow file, with no model involved (boundary 4).
struct SynthesizerTests {
  typealias Action = InteractionTrace.Action

  static let header = try! Synthesizer.Header(
    id: "auth.sign-in-open-settings", name: "Sign in and open Settings",
    intent: "Sign in with the test user, then open the Settings tab",
    launch: AppLaunch(clearState: true, arguments: [Template(literal: "-crampetTestMode")]))

  @Test func signsInAndOpensSettings() throws {
    let welcome = Screen(
      N(.staticText, text: "Welcome"),
      N(.button, identifier: "welcome.signIn", label: "Sign in"))
    let signIn = Screen(
      N(.textField, identifier: "signIn.email", label: "Email"),
      N(.secureTextField, identifier: "signIn.password", label: "Password"),
      N(.button, label: "Continue"))
    let home = Screen(
      N(.staticText, identifier: "home.greeting", text: "Hello, Ada"),
      N(
        .tabBar,
        children: [N(.tab, identifier: "house", label: "Home"), N(.tab, label: "Settings")]))
    let settings = Screen(
      N(.staticText, identifier: "settings.email", text: "ada@example.com"),
      N(.button, identifier: "settings.signOut", label: "Sign out"))

    let trace = InteractionTrace([
      try act(.tap, on: welcome, "e3"),
      .stepBoundary(at: .now, intent: "Open the sign-in screen"),
      .note(at: .now, text: "On the sign-in screen"),
      // A refused tap is not part of the journey.
      try act(.tap, on: welcome, "e3", outcome: .failed(message: "stale ref e3")),
      try act(.fill(text: "ada@example.com"), on: signIn, "e2"),
      try act(.fillSecret(name: "TEST_USER_PASSWORD"), on: signIn, "e3"),
      .stepBoundary(at: .now, intent: "Enter the test user's credentials"),
      try act(.hideKeyboard, outcome: .unchanged),
      try act(.tap, on: signIn, "e4"),
      .stepBoundary(at: .now, intent: "Submit the sign-in form"),
      .user(at: .now, text: "Looks right"),
      try act(.waitFor(state: .visible, text: "Settings", waited: .seconds(7)), on: home, "e5"),
      try act(.tap, on: home, "e5"),
      .stepBoundary(at: .now, intent: "Open the Settings tab"),
      .finish(
        InteractionTrace.Finish(
          at: .now, summary: "Signed in and opened Settings",
          assertions: [
            InteractionTrace.ProposedAssertion(
              "Settings shows the user's email", .text(equals: "ada@example.com"),
              on: try target(settings, "e2")),
            InteractionTrace.ProposedAssertion(
              "Settings offers to sign out", .visible, on: try target(settings, "e3")),
          ])),
    ])
    let plan = try Plan(
      intents: ["Sign in", "Open Settings"], vars: ["TEST_USER_EMAIL"],
      secrets: ["TEST_USER_PASSWORD"])
    let flow = try Synthesizer().draft(
      Self.header, plan: plan, trace: trace,
      variables: ["TEST_USER_EMAIL": "ada@example.com", "UNUSED": "Ada"])

    #expect(
      flow.yaml == """
        crampet: 0
        id: auth.sign-in-open-settings
        name: Sign in and open Settings
        intent: Sign in with the test user, then open the Settings tab
        preconditions:
          launchApp:
            clearState: true
            arguments: ["-crampetTestMode"]
        steps:
          - id: s1
            intent: Open the sign-in screen
            tapOn:
              selector: { id: "welcome.signIn" }
              fallbacks: [{ role: button, label: "Sign in" }]
          - id: s2
            intent: "Enter the test user's credentials: type ${vars.TEST_USER_EMAIL} into “Email”"
            inputText:
              selector: { id: "signIn.email" }
              fallbacks: [{ role: textField, label: "Email" }]
              text: "${vars.TEST_USER_EMAIL}"
          - id: s3
            intent: "Enter the test user's credentials: type ${secrets.TEST_USER_PASSWORD} into “Password”"
            inputText:
              selector: { id: "signIn.password" }
              fallbacks: [{ role: secureTextField, label: "Password" }]
              text: "${secrets.TEST_USER_PASSWORD}"
          - id: s4
            intent: Submit the sign-in form
            tapOn:
              selector: { role: button, label: "Continue" }
          - id: s5
            intent: Open the Settings tab
            tapOn:
              selector: { role: tab, label: "Settings" }
            timeoutMs: 14000
          - id: s6
            intent: Settings shows the user's email
            assertText:
              selector: { id: "settings.email" }
              equals: "${vars.TEST_USER_EMAIL}"
          - id: s7
            intent: Settings offers to sign out
            assertVisible:
              selector: { id: "settings.signOut" }

        """)
    // A draft is a flow file the strict reader takes as it is.
    #expect(try Flow(yaml: flow.yaml) == flow)
  }

  @Test func reusesFlowsAndRelaunchesWithTheSameArguments() throws {
    let list = Screen(N(.button, label: "Add card"))
    let trace = InteractionTrace([
      try act(.relaunch(clearState: true)),
      try act(.tap, on: list, "e2"),
    ])
    let plan = try Plan(intents: ["Add a card"], reusedFlows: ["auth.login"])
    let flow = try Synthesizer().draft(Self.header, plan: plan, trace: trace)

    #expect(
      flow.yaml.steps == """
        steps:
          - id: s1
            intent: Run auth.login
            runFlow:
              ref: auth.login
          - id: s2
            intent: Relaunch the app with no data
            launchApp:
              clearState: true
              arguments: ["-crampetTestMode"]
          - id: s3
            intent: "Tap “Add card”"
            tapOn:
              selector: { role: button, label: "Add card" }

        """)
  }

  /// id → role and label → the same inside an ancestor → index → point (docs/06-agents.md §1).
  @Test func picksTheBestSelectorThatFindsTheElementAlone() throws {
    let screen = Screen(
      N(
        .cell, identifier: "card.visa",
        children: [N(.button, identifier: "card.delete", label: "Delete")]),
      N(
        .cell, label: "Mastercard",
        children: [N(.button, identifier: "card.delete", label: "Delete")]),
      N(.button, frame: Rect(x: 300, y: 40, width: 40, height: 40)),
      N(.button, frame: Rect(x: 340, y: 40, width: 40, height: 40)),
      N(.image, frame: Rect(x: 0, y: 600, width: 400, height: 200)))
    let trace = InteractionTrace([
      try act(.tap, on: screen, "e3"),
      try act(.tap, on: screen, "e5"),
      try act(.tap, on: screen, "e7"),
      try act(.tap, on: screen, "e8"),
    ])
    let flow = try Synthesizer().draft(
      Self.header, plan: try Plan(intents: ["Delete cards"]), trace: trace)

    #expect(
      flow.yaml.steps == """
        steps:
          - id: s1
            intent: "Tap “Delete”"
            tapOn:
              selector: { id: "card.delete", childOf: { id: "card.visa" } }
              fallbacks: [{ role: button, label: "Delete", childOf: { id: "card.visa" } }]
          - id: s2
            intent: "Tap “Delete”"
            tapOn:
              selector: { id: "card.delete", childOf: { role: cell, label: "Mastercard" } }
              fallbacks: [{ role: button, label: "Delete", childOf: { role: cell, label: "Mastercard" } }]
          - id: s3
            intent: Tap the button
            tapOn:
              selector: { role: button, index: 3 }
            note: "Grade D selector: by position, nothing names this element alone"
          - id: s4
            intent: Tap the image
            tapOn:
              selector: { role: image }
            note: "Grade D selector: by position, nothing names this element alone"

        """)
  }

  @Test func waitsImplicitlyAndOnlyWritesAWaitNoActionFollows() throws {
    let loading = Screen(
      N(.indicator, identifier: "loading", label: "Loading"), N(.button, label: "Retry"))
    let loaded = Screen(N(.staticText, identifier: "list.title", text: "Cards"))
    let trace = InteractionTrace([
      // Gone after 1 s: a wait, with the default timeout.
      try act(.waitFor(state: .gone, text: nil, waited: .seconds(1)), on: loading, "e2"),
      // Shown after 9 s and not acted on: a wait, twice as long, in whole seconds.
      try act(
        .waitFor(state: .visible, text: "Cards", waited: .milliseconds(9_200)), on: loaded, "e2"),
      // Text that never showed: nothing to write.
      try act(.waitFor(state: .visible, text: "Nope", waited: .seconds(30)), outcome: .timedOut),
      // Text with no element, which only its absence can say.
      try act(.waitFor(state: .gone, text: "Spinner", waited: .zero)),
    ])
    let flow = try Synthesizer().draft(
      Self.header, plan: try Plan(intents: ["Wait"]), trace: trace)

    #expect(
      flow.yaml.steps == """
        steps:
          - id: s1
            intent: "Wait for “Loading” to go"
            waitFor:
              selector: { id: "loading" }
              state: absent
          - id: s2
            intent: "Wait for “Cards”"
            waitFor:
              selector: { id: "list.title" }
            timeoutMs: 19000
          - id: s3
            intent: "Wait for “Spinner” to go"
            waitFor:
              selector: { text: "Spinner" }
              state: absent

        """)
  }

  @Test func scrollsToTheNextElementItActsOn() throws {
    let list = Screen(
      N(.scrollView, children: [N(.cell, identifier: "row.single-use", label: "Single-use card")]))
    let trace = InteractionTrace([
      try act(.scroll(direction: .down), on: list, "e2"),
      try act(.scroll(direction: .down), outcome: .unchanged),
      try act(.scroll(direction: .down)),
      try act(.tap, on: list, "e3"),
      .stepBoundary(at: .now, intent: "Open the single-use card"),
      // The keyboard wasn't up and the content ended: no steps.
      try act(.hideKeyboard, outcome: .unchanged),
      try act(.scroll(direction: .up), outcome: .unchanged),
    ])
    let flow = try Synthesizer().draft(
      Self.header, plan: try Plan(intents: ["Open the single-use card"]), trace: trace)

    #expect(
      flow.yaml.steps == """
        steps:
          - id: s1
            intent: "Open the single-use card: scroll to “Single-use card”"
            scrollUntilVisible:
              selector: { id: "row.single-use" }
              fallbacks: [{ role: cell, label: "Single-use card" }]
          - id: s2
            intent: "Open the single-use card: tap “Single-use card”"
            tapOn:
              selector: { id: "row.single-use" }
              fallbacks: [{ role: cell, label: "Single-use card" }]

        """)
  }

  @Test func answersAlertsThatArePartOfTheJourney() throws {
    let trace = InteractionTrace([
      try act(.handleAlert(response: .tap(button: "Delete"))),
      try act(.handleAlert(response: .accept)),
    ])
    let flow = try Synthesizer().draft(
      Self.header, plan: try Plan(intents: ["Confirm"]), trace: trace)
    #expect(
      flow.steps.map(\.action) == [.handleAlert(.tap("Delete")), .handleAlert(.accept)])
  }

  @Test func takesTheLastFinishAfterARejectedRecording() throws {
    let screen = Screen(N(.staticText, identifier: "done", text: "Done"))
    let first = InteractionTrace.ProposedAssertion(
      "Shows Done", .visible, on: try target(screen, "e2"))
    let trace = InteractionTrace([
      try act(.tap, on: screen, "e2"),
      .finish(InteractionTrace.Finish(at: .now, summary: "First", assertions: [first])),
      .user(at: .now, text: "Check the text instead"),
      .finish(
        InteractionTrace.Finish(
          at: .now, summary: "Second",
          assertions: [
            InteractionTrace.ProposedAssertion(
              "Says Done", .text(equals: "Done"), on: try target(screen, "e2"))
          ])),
    ])
    let flow = try Synthesizer().draft(
      Self.header, plan: try Plan(intents: ["Finish"]), trace: trace)
    #expect(flow.steps.map(\.intent) == ["Tap “Done”", "Says Done"])
  }

  @Test(
    arguments: [
      (Action.Kind.longPress, CrampetError.Code.unsupported),
      (.swipe(direction: .left), .unsupported),
    ])
  func refusesWhatFlowsCantSay(_ kind: Action.Kind, _ code: CrampetError.Code) throws {
    let screen = Screen(N(.cell, label: "Row"))
    let trace = InteractionTrace([try act(kind, on: screen, "e2")])
    let error = #expect(throws: CrampetError.self) {
      try Synthesizer().draft(Self.header, plan: try Plan(intents: ["Row"]), trace: trace)
    }
    #expect(error?.code == code)
  }

  @Test func refusesATargetOnASystemSurface() throws {
    let screen = Screen(
      root: N(.application, label: "SampleApp"),
      system: [N(.alert, label: "Allow?", children: [N(.button, label: "Allow")])])
    let trace = InteractionTrace([try act(.tap, on: screen, "e3")])
    let error = #expect(throws: CrampetError.self) {
      try Synthesizer().draft(Self.header, plan: try Plan(intents: ["Allow"]), trace: trace)
    }
    #expect(error?.code == .invalidArguments)
  }

  @Test func refusesAnActionWithoutItsElement() {
    #expect(throws: CrampetError.self) { try Action(at: .now, .tap, outcome: .changed) }
  }

  @Test func aDecodedActionWithoutItsElementIsRefused() throws {
    let screen = Screen(N(.button, label: "Go"))
    let encoded = try JSONEncoder().encode(try act(.tap, on: screen, "e2"))
    var entry = try #require(JSONSerialization.jsonObject(with: encoded) as? [String: Any])
    var action = try #require(entry["action"] as? [String: Any])
    var payload = try #require(action["_0"] as? [String: Any])
    payload["target"] = nil
    action["_0"] = payload
    entry["action"] = action
    let decoded = try JSONDecoder().decode(
      InteractionTrace.Entry.self, from: JSONSerialization.data(withJSONObject: entry))
    let error = #expect(throws: CrampetError.self) {
      try Synthesizer().draft(
        Self.header, plan: try Plan(intents: ["Go"]), trace: InteractionTrace([decoded]))
    }
    #expect(error?.code == .invalidArguments)
  }

  @Test func aRelaunchKeepsTheAppsDataUnlessItCleared() throws {
    let trace = InteractionTrace([
      try act(.relaunch(clearState: false)), try act(.relaunch(clearState: true)),
    ])
    let flow = try Synthesizer().draft(
      Self.header, plan: try Plan(intents: ["Relaunch"]), trace: trace)
    let launches = flow.steps.compactMap { step -> Bool? in
      if case .launchApp(let launch) = step.action { launch.clearState } else { nil }
    }
    #expect(launches == [false, true])
    #expect(flow.steps.map(\.intent) == ["Relaunch the app", "Relaunch the app with no data"])
  }

  /// Only `tapOn` can run a point, so a step that needs one for anything else is refused.
  @Test func writesAPointOnlyForATap() throws {
    let other = Screen(N(.image))
    let gone = try target(Screen(N(.button, label: "Go")), "e2").fingerprint
    let element = InteractionTrace.Target(gone, on: other.snapshot)
    let tap = try Action(at: .now, .tap, on: element, outcome: .changed)
    let flow = try Synthesizer().draft(
      Self.header, plan: try Plan(intents: ["Go"]), trace: InteractionTrace([.action(tap)]))
    #expect(flow.steps.count == 1)
    #expect(flow.steps[0].note?.hasPrefix("Grade F") == true)

    let fill = try Action(at: .now, .fill(text: "hi"), on: element, outcome: .changed)
    let scroll = try act(.scroll(direction: .down))
    for trace in [[.action(fill)], [scroll, .action(tap)]] as [[InteractionTrace.Entry]] {
      let error = #expect(throws: CrampetError.self) {
        try Synthesizer().draft(
          Self.header, plan: try Plan(intents: ["Go"]), trace: InteractionTrace(trace))
      }
      #expect(error?.code == .invalidArguments)
    }
  }

  @Test func aWaitWithNoStepGivesItsTimeToTheNextOne() throws {
    let alert = Screen(
      root: N(.application, label: "SampleApp"),
      system: [N(.alert, label: "Allow?", children: [N(.button, label: "Allow")])])
    let screen = Screen(N(.button, label: "Continue"))
    let trace = InteractionTrace([
      try act(.waitFor(state: .visible, text: "Allow?", waited: .seconds(8)), on: alert, "e2"),
      try act(.handleAlert(response: .accept)),
      try act(.waitFor(state: .visible, text: "Ready", waited: .seconds(9))),
      try act(.tap, on: screen, "e2"),
      try act(.waitFor(state: .gone, text: "Loading", waited: .seconds(1))),
    ])
    let flow = try Synthesizer().draft(
      Self.header, plan: try Plan(intents: ["Wait"]), trace: trace)
    #expect(
      flow.yaml.steps == """
        steps:
          - id: s1
            intent: Accept the alert
            handleAlert:
              action: accept
            timeoutMs: 16000
          - id: s2
            intent: "Tap “Continue”"
            tapOn:
              selector: { role: button, label: "Continue" }
            timeoutMs: 18000
          - id: s3
            intent: "Wait for “Loading” to go"
            waitFor:
              selector: { text: "Loading" }
              state: absent

        """)
  }

  @Test func leavesRedactedSecretsOutOfSelectorsAndAssertions() throws {
    let screen = Screen(
      N(.staticText, text: "Signed in as ${secrets.USER}"), N(.staticText, text: "Hello"))
    let assertion = InteractionTrace.ProposedAssertion(
      "Says who is signed in", .text(equals: "Signed in as ${secrets.USER}"),
      on: try target(screen, "e2"))
    let trace = InteractionTrace([
      .finish(InteractionTrace.Finish(at: .now, summary: "Done", assertions: [assertion]))
    ])
    let flow = try Synthesizer().draft(
      Self.header, plan: try Plan(intents: ["Check"]), trace: trace)
    #expect(
      flow.yaml.steps == """
        steps:
          - id: s1
            intent: Says who is signed in
            assertVisible:
              selector: { role: staticText, index: 0 }
            note: "The text holds a secret, which flows can't assert: this checks the element shows"

        """)
  }

  @Test func writesAVariablesValueAsTheVariableEverywhere() throws {
    let screen = Screen(
      N(.cell, label: "ada", children: [N(.button, label: "Open")]),
      N(.staticText, identifier: "user", text: "ada"))
    let assertion = InteractionTrace.ProposedAssertion(
      "Shows the user", .text(equals: "ada"), on: try target(screen, "e4"))
    let trace = InteractionTrace([
      try act(.tap, on: screen, "e2"),
      .finish(InteractionTrace.Finish(at: .now, summary: "Done", assertions: [assertion])),
    ])
    let flow = try Synthesizer().draft(
      Self.header, plan: try Plan(intents: ["Open"], vars: ["USER"]), trace: trace,
      variables: ["USER": "ada"])
    #expect(
      flow.yaml.steps == """
        steps:
          - id: s1
            intent: "Tap “ada”"
            tapOn:
              selector: { role: cell, label: "${vars.USER}" }
          - id: s2
            intent: Shows the user
            assertText:
              selector: { id: "user" }
              equals: "${vars.USER}"

        """)
  }

  @Test func aScrollKeepsThePlanStepItEndedInAndStopsAtARelaunch() throws {
    let screen = Screen(N(.button, label: "Delete"))
    let trace = InteractionTrace([
      try act(.scroll(direction: .down)),
      .stepBoundary(at: .now, intent: "Find the delete button"),
      try act(.tap, on: screen, "e2"),
      .stepBoundary(at: .now, intent: "Delete the account"),
      try act(.scroll(direction: .down)),
      try act(.relaunch(clearState: false)),
      try act(.tap, on: screen, "e2"),
    ])
    let flow = try Synthesizer().draft(
      Self.header, plan: try Plan(intents: ["Delete"]), trace: trace)
    #expect(
      flow.steps.map(\.intent) == [
        "Find the delete button", "Delete the account", "Relaunch the app", "Tap “Delete”",
      ])
  }

  @Test func traceRoundTripsThroughJSON() throws {
    let screen = Screen(N(.button, identifier: "go", label: "Go"))
    let trace = InteractionTrace([
      try act(.fill(text: "hi"), on: screen, "e2"),
      try act(.waitFor(state: .gone, text: "Go", waited: .milliseconds(1_500)), on: screen, "e2"),
      try act(.handleAlert(response: .tap(button: "OK")), outcome: .failed(message: "no alert")),
      .stepBoundary(at: Date(timeIntervalSince1970: 0), intent: "Go"),
      .finish(
        InteractionTrace.Finish(
          at: .now, summary: "Went",
          assertions: [.init("Go shows", .visible, on: try target(screen, "e2"))])),
    ])
    let decoded = try JSONDecoder().decode(
      InteractionTrace.self, from: JSONEncoder().encode(trace))
    #expect(decoded == trace)
  }

  // MARK: - Support

  private func target(_ screen: Screen, _ ref: String) throws -> InteractionTrace.Target {
    try #require(InteractionTrace.Target(ElementRef(rawValue: ref), on: screen.snapshot))
  }

  private func act(
    _ kind: Action.Kind, on screen: Screen? = nil, _ ref: String? = nil,
    outcome: Action.Outcome = .changed
  ) throws -> InteractionTrace.Entry {
    let target = try screen.map { try self.target($0, ref ?? "") }
    return .action(try Action(at: .now, kind, on: target, outcome: outcome))
  }
}

extension String {
  /// From `steps:` on: the part a test about steps checks.
  fileprivate var steps: String {
    range(of: "steps:\n").map { String(self[$0.lowerBound...]) } ?? self
  }
}

/// A screen built from `N`s, numbered in tree order from the application (`e1`).
private struct Screen {
  let snapshot: Snapshot

  init(_ elements: N...) {
    self.init(root: N(.application, label: "SampleApp", children: elements))
  }

  init(root: N, system: [N] = []) {
    var number = 0
    snapshot = Snapshot(
      generation: 1, appID: "app", root: root.tree(numbering: &number),
      system: system.map { $0.tree(numbering: &number) }, screen: Size(width: 400, height: 800),
      takenAt: Date(timeIntervalSince1970: 0))
  }
}

/// A node to build, without a ref yet.
private struct N {
  let role: Role
  let identifier: String?
  let label: String?
  let text: String?
  let frame: Rect
  let children: [N]

  init(
    _ role: Role, identifier: String? = nil, label: String? = nil, text: String? = nil,
    frame: Rect = Rect(x: 0, y: 100, width: 300, height: 44), children: [N] = []
  ) {
    self.role = role
    self.identifier = identifier
    self.label = label
    self.text = text
    self.frame = frame
    self.children = children
  }

  func tree(numbering number: inout Int) -> ElementNode {
    number += 1
    let ref = ElementRef(number)
    var nodes: [ElementNode] = []
    for child in children { nodes.append(child.tree(numbering: &number)) }
    return ElementNode(
      ref: ref, role: role, nativeType: role.rawValue, identifier: identifier, label: label,
      text: text, frame: frame, children: nodes)
  }
}
