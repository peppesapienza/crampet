// Generates this folder's golden files from the Swift build (#279). Not compiled here: copy it into
// packages/core/Tests/AuthoringTests, run
// `swift test --package-path packages/core --filter GoldenGeneration`, then delete the copy.
//
// No recorded session in packages/ui/Fixtures/sessions keeps a trace (`authored-flow`'s events
// name each action's target only), so the traces are built here: each case is
// `<name>.trace.json` (as the session folder's `trace.json` has it), `cases.json` (the header,
// plan and variables) and what Swift's `Synthesizer` made of it: `<name>.flow.yaml`, or
// `<name>.error` (`CODE: message`).
import CrampetAuthoring
import CrampetDevice
import CrampetFlows
import CrampetPrimitives
import Foundation
import Testing

struct GoldenGeneration {
  /// The repo, from packages/core/Tests/AuthoringTests/GoldenGeneration.swift.
  static let root = URL(filePath: #filePath).deletingLastPathComponent()
    .deletingLastPathComponent().deletingLastPathComponent().deletingLastPathComponent()
    .deletingLastPathComponent()
  static let golden = root.appending(path: "crates/authoring/tests/golden")
  static let date = Date(timeIntervalSince1970: 1_764_930_000)

  static var encoder: JSONEncoder {
    let encoder = JSONEncoder()
    encoder.outputFormatting = [.sortedKeys, .withoutEscapingSlashes, .prettyPrinted]
    encoder.dateEncodingStrategy = .iso8601
    return encoder
  }

  struct Case: Encodable {
    let name: String
    let id: String
    let title: String
    let intent: String
    /// `nil`: the header has no launch.
    let launchArguments: [String]?
    let clearState: Bool
    let intents: [String]
    let reusedFlows: [String]
    let vars: [String]
    let secrets: [String]
    let variables: [String: String]
    let defaultTimeoutMs: Int
    let hasAction: Bool
  }

  typealias Action = InteractionTrace.Action

  func target(_ screen: Snapshot, _ ref: String) -> InteractionTrace.Target {
    InteractionTrace.Target(ElementRef(rawValue: ref), on: screen)!
  }

  func act(
    _ kind: Action.Kind, _ screen: Snapshot? = nil, _ ref: String = "",
    _ outcome: Action.Outcome = .changed
  ) -> InteractionTrace.Entry {
    .action(try! Action(at: Self.date, kind, on: screen.map { target($0, ref) }, outcome: outcome))
  }

  func mark(_ intent: String) -> InteractionTrace.Entry {
    .stepBoundary(at: Self.date, intent: intent)
  }

  func finish(_ assertions: [InteractionTrace.ProposedAssertion]) -> InteractionTrace.Entry
  {
    .finish(InteractionTrace.Finish(at: Self.date, summary: "Done", assertions: assertions))
  }

  func check(
    _ intent: String, _ check: InteractionTrace.ProposedAssertion.Check, _ screen: Snapshot,
    _ ref: String
  ) -> InteractionTrace.ProposedAssertion {
    InteractionTrace.ProposedAssertion(intent, check, on: target(screen, ref))
  }

  @Test func generate() throws {
    // The sample app's screens (fixtures/sample-ios-app), as the driver normalises them.
    let welcome = screen(
      N(.staticText, text: "Welcome to SampleApp"),
      N(.button, identifier: "welcome.signIn", label: "Sign in"),
      N(.button, label: "Create account", frame: Rect(x: 20, y: 200, width: 360, height: 44)))
    let signIn = screen(
      N(.navigationBar, label: "Sign in", children: [N(.button, label: "Back")]),
      N(.textField, identifier: "signIn.email", label: "Email"),
      N(.secureTextField, identifier: "signIn.password", label: "Password"),
      N(.button, identifier: "signIn.submit", label: "Continue"))
    let home = screen(
      N(.staticText, identifier: "home.greeting", text: "Welcome back, qa@example.com"),
      N(
        .tabBar,
        children: [
          N(.tab, label: "Home"), N(.tab, label: "Pay"), N(.tab, label: "Settings"),
        ]))
    let settings = screen(
      N(.staticText, identifier: "settings.email", text: "qa@example.com"),
      N(.switch, label: "Dark Mode"),
      N(.button, identifier: "settings.signOut", label: "Sign out"))
    let pay = screen(
      N(
        .scrollView, identifier: "pay.list",
        children: (1...6).map { N(.cell, label: "Row \($0)") }
          + [N(.cell, children: [N(.button, label: "Pay €4.99")])]))
    let cards = screen(
      N(.cell, text: "Visa", children: [N(.button, label: "Delete")]),
      N(.cell, text: "Mastercard", children: [N(.button, label: "Delete")]),
      N(.cell, text: "Amex", children: [N(.button, label: "Delete")]))
    let alertScreen = screen(
      root: N(.application, label: "SampleApp"),
      system: [
        N(
          .alert, label: "Delete card?",
          children: [N(.button, label: "Cancel"), N(.button, label: "Delete")])
      ])
    let unicode = screen(
      N(.button, label: "Café au lait"), N(.staticText, identifier: "order.total", text: "€4,99"),
      N(.button, label: "  "), N(.button, label: "${secrets.TOKEN}"))

    var cases: [Case] = []
    func add(
      _ name: String, intents: [String], reused: [String] = [], vars: [String] = [],
      secrets: [String] = [], variables: [String: String] = [:], launch: [String]? = ["-crampetTestMode"],
      clearState: Bool = true, defaultTimeoutMs: Int = 10_000, _ entries: [InteractionTrace.Entry]
    ) throws {
      let trace = InteractionTrace(entries)
      try Self.encoder.encode(trace).write(to: Self.golden.appending(path: "\(name).trace.json"))
      let header = Synthesizer.Header(
        id: FlowID(rawValue: "golden.\(name)"), name: "Golden \(name)",
        intent: "Check synthesis: \(name)",
        launch: try launch.map {
          try AppLaunch(clearState: clearState, arguments: $0.map { Template(literal: $0) })
        })
      let plan = try Plan(
        intents: intents, reusedFlows: reused.map { FlowID(rawValue: $0) }, vars: vars,
        secrets: secrets)
      let synthesizer = Synthesizer(defaultTimeout: .milliseconds(defaultTimeoutMs))
      do {
        let flow = try synthesizer.draft(header, plan: plan, trace: trace, variables: variables)
        try flow.yaml.write(
          to: Self.golden.appending(path: "\(name).flow.yaml"), atomically: true, encoding: .utf8)
      } catch let error as CrampetError {
        try "\(error.code.rawValue): \(error.message)\n".write(
          to: Self.golden.appending(path: "\(name).error"), atomically: true, encoding: .utf8)
      }
      cases.append(
        Case(
          name: name, id: "golden.\(name)", title: "Golden \(name)",
          intent: "Check synthesis: \(name)", launchArguments: launch, clearState: clearState,
          intents: intents, reusedFlows: reused, vars: vars, secrets: secrets,
          variables: variables, defaultTimeoutMs: defaultTimeoutMs, hasAction: true))
    }

    try add(
      "sign-in-open-settings", intents: ["Sign in", "Open Settings"], reused: [],
      vars: ["TEST_USER_EMAIL"], secrets: ["TEST_USER_PASSWORD"],
      variables: ["TEST_USER_EMAIL": "qa@example.com"],
      [
        act(.tap, welcome, "e3"),
        mark("Open the sign-in screen"),
        .note(at: Self.date, text: "Signing in"),
        act(.fill(text: "qa@example.com"), signIn, "e4"),
        act(.fillSecret(name: "TEST_USER_PASSWORD"), signIn, "e5"),
        act(.hideKeyboard),
        act(.tap, signIn, "e6"),
        mark("Sign in"),
        act(.waitFor(state: .visible, text: "Settings", waited: .milliseconds(6_400)), home, "e6"),
        act(.tap, home, "e6"),
        mark("Open Settings"),
        finish([
          check("Settings shows the email", .text(equals: "qa@example.com"), settings, "e2"),
          check("Sign out shows", .visible, settings, "e4"),
        ]),
      ])
    try add(
      "back-and-create-account", intents: ["Go back"], launch: nil,
      [
        act(.back, signIn, "e3"),
        act(.tap, welcome, "e4"),
        act(.fill(text: "New user"), signIn, "e4"),
      ])
    try add(
      "scroll-to-pay", intents: ["Find the pay button", "Pay"], reused: ["auth.login"],
      [
        act(.scroll(direction: .down), pay, "e2"),
        act(.scroll(direction: .down)),
        act(.scroll(direction: .down), nil, "", .unchanged),
        mark("Find the pay button"),
        act(.scroll(direction: .left)),
        act(.scroll(direction: .left)),
        act(.scroll(direction: .left)),
        act(.scroll(direction: .left)),
        act(.scroll(direction: .left)),
        act(.scroll(direction: .left)),
        act(.tap, pay, "e10"),
        mark("Pay"),
      ])
    try add(
      "delete-the-second-card", intents: ["Delete Mastercard"],
      [
        act(.tap, cards, "e5"),
        act(.waitFor(state: .visible, text: "Delete card?", waited: .seconds(12)), alertScreen, "e2"),
        act(.handleAlert(response: .tap(button: "Delete"))),
        act(.handleAlert(response: .dismiss)),
        act(.waitFor(state: .gone, text: "Mastercard", waited: .milliseconds(5_001))),
        mark("Delete Mastercard"),
      ])
    try add(
      "relaunch-keeps-arguments", intents: ["Relaunch"], clearState: false,
      [
        act(.scroll(direction: .down)),
        act(.relaunch(clearState: false)),
        act(.relaunch(clearState: true)),
        act(.tap, welcome, "e3"),
      ])
    try add(
      "unicode-and-unselectable", intents: ["Order"], vars: ["DRINK", "OTHER"],
      variables: ["DRINK": "Café au lait", "OTHER": "Café au lait"], defaultTimeoutMs: 2_000,
      [
        act(.tap, unicode, "e2"),
        act(.waitFor(state: .visible, text: "€4,99", waited: .milliseconds(1_200)), unicode, "e3"),
        act(.tap, unicode, "e4"),
        act(.tap, unicode, "e5"),
        finish([
          check("Shows the total", .text(equals: "€4,99"), unicode, "e3"),
          check("Shows the drink", .text(equals: "Café au lait"), unicode, "e2"),
        ]),
      ])
    try add("refuses-a-long-press", intents: ["Hold"], [act(.longPress, welcome, "e3")])
    try add(
      "refuses-a-system-target", intents: ["Allow"], [act(.tap, alertScreen, "e3")])
    try add(
      "refuses-scrolling-to-a-point", intents: ["Scroll"],
      [
        act(.scroll(direction: .down)),
        .action(
          try Action(
            at: Self.date, .tap,
            on: InteractionTrace.Target(target(welcome, "e3").fingerprint, on: pay),
            outcome: .changed)),
      ])

    try Self.encoder.encode(cases).write(to: Self.golden.appending(path: "cases.json"))
  }
}

private func screen(_ elements: N...) -> Snapshot {
  screen(root: N(.application, label: "SampleApp", children: elements))
}

private func screen(root: N, system: [N] = []) -> Snapshot {
  var number = 0
  return Snapshot(
    generation: 1, appID: "app", root: root.tree(numbering: &number),
    system: system.map { $0.tree(numbering: &number) }, screen: Size(width: 400, height: 800),
    takenAt: GoldenGeneration.date)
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
