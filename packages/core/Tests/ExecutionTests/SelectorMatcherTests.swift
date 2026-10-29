import CrampetDevice
import CrampetExecution
import CrampetFlows
import CrampetPrimitives
import Foundation
import Testing

struct SelectorMatcherTests {
  private let matcher = SelectorMatcher { variable in
    switch variable {
    case .value("EMAIL"): "ada@example.com"
    default: throw CrampetError(code: .invalidArguments, message: "no \(variable)")
    }
  }

  @Test func matchesEveryKeyExactly() throws {
    let screen = Screen(
      N(.textField, identifier: "signIn.email", label: "Email"),
      N(.button, label: "Continue"),
      N(.staticText, text: "Continue"),
      N(.switch, label: "Notifications", value: "1"))
    #expect(try ref(of: ElementSelector(identifier: "signIn.email"), in: screen) == "e2")
    #expect(try ref(of: ElementSelector(role: .button, label: "Continue"), in: screen) == "e3")
    #expect(try ref(of: ElementSelector(text: "Continue"), in: screen) == "e4")
    #expect(try ref(of: ElementSelector(label: "Notifications", value: "1"), in: screen) == "e5")
    #expect(try match(ElementSelector(label: "Notifications", value: "0"), in: screen) == .none)
    #expect(try match(ElementSelector(identifier: "signIn"), in: screen) == .none)
  }

  @Test func normalisesBothSidesButStaysCaseSensitive() throws {
    let screen = Screen(
      N(.button, label: "  Sign \n in  "), N(.staticText, text: "Cafe\u{301} au lait"))
    #expect(try ref(of: ElementSelector(label: "Sign in"), in: screen) == "e2")
    #expect(try ref(of: ElementSelector(label: " Sign  in"), in: screen) == "e2")
    #expect(try ref(of: ElementSelector(text: "Café au lait"), in: screen) == "e3")
    #expect(try match(ElementSelector(label: "sign in"), in: screen) == .none)
  }

  @Test func containsAndMatchesAreOptIn() throws {
    let screen = Screen(N(.staticText, text: "Card ending 4242"), N(.button, label: "Pay €12"))
    #expect(
      try ref(of: ElementSelector(text: .contains(Template(literal: "ending"))), in: screen) == "e2"
    )
    #expect(
      try match(ElementSelector(text: .contains(Template(literal: "Ending"))), in: screen) == .none)
    let pattern = try ElementSelector.TextMatch.matching(#"Card ending \d{4}"#)
    #expect(try ref(of: ElementSelector(text: pattern), in: screen) == "e2")
    let partial = try ElementSelector.TextMatch.matching(#"ending \d{4}"#)
    #expect(try match(ElementSelector(text: partial), in: screen) == .none)
  }

  @Test func resolvesVariables() throws {
    let screen = Screen(N(.staticText, text: "Signed in as ada@example.com"))
    let selector = try ElementSelector(text: .equals(Template("Signed in as ${vars.EMAIL}")))
    #expect(try ref(of: selector, in: screen) == "e2")
    let unknown = try ElementSelector(text: .equals(Template("${vars.NAME}")))
    #expect(throws: CrampetError.self) { try matcher.match(unknown, in: screen.snapshot) }
  }

  @Test func severalMatchesAreAmbiguousUnlessIndexed() throws {
    let screen = Screen(
      N(.cell, label: "Card"), N(.cell, label: "Card"), N(.cell, label: "Card"))
    #expect(try refs(of: ElementSelector(label: "Card"), in: screen) == ["e2", "e3", "e4"])
    #expect(try ref(of: ElementSelector(label: "Card", index: 1), in: screen) == "e3")
    #expect(try match(ElementSelector(label: "Card", index: 3), in: screen) == .none)
  }

  @Test func countsANodeNestedInItsTwinOnce() throws {
    // SwiftUI's alert buttons on iOS 27: the inner twin's children stay findable.
    let screen = Screen(
      N(
        .alert, label: "Delete card?",
        children: [
          N(
            .button, identifier: "suc.deleteCancel", label: "Cancel",
            children: [
              N(
                .button, identifier: "suc.deleteCancel", label: "Cancel",
                children: [N(.staticText, text: "Cancel")])
            ])
        ]))
    #expect(try ref(of: ElementSelector(identifier: "suc.deleteCancel"), in: screen) == "e3")
    #expect(try ref(of: ElementSelector(text: "Cancel"), in: screen) == "e5")
  }

  @Test func countsATextThatRepeatsItsParentOnce() throws {
    // A NavigationLink row: SwiftUI puts the button's title inside it as a static text.
    let row = "Single-use card"
    let screen = Screen(
      N(
        .list, identifier: "pay.list",
        children: [
          N(
            .cell,
            children: [
              N(.button, label: row, children: [N(.staticText, label: row, text: row)])
            ])
        ]))
    #expect(
      try ref(of: ElementSelector(label: .equals(Template(literal: row))), in: screen) == "e4")
    let button = try ElementSelector(role: .button, label: .equals(Template(literal: row)))
    #expect(try ref(of: button, in: screen) == "e4")
    // A selector the button doesn't match still finds the text.
    let text = try ElementSelector(role: .staticText, label: .equals(Template(literal: row)))
    #expect(try ref(of: text, in: screen) == "e5")
    #expect(try ref(of: ElementSelector(text: .equals(Template(literal: row))), in: screen) == "e5")
    // Relations still see the text (D24).
    let containing = try ElementSelector(
      role: .button, relations: [.containsChild: .init(label: .equals(Template(literal: row)))])
    #expect(try ref(of: containing, in: screen) == "e4")
    let inACell = try ElementSelector(
      label: .equals(Template(literal: row)), relations: [.childOf: .init(role: .cell)])
    #expect(try ref(of: inACell, in: screen) == "e4")
    // An index counts what a user sees.
    let first = try ElementSelector(label: .equals(Template(literal: row)), index: 0)
    #expect(try ref(of: first, in: screen) == "e4")
    let second = try ElementSelector(label: .equals(Template(literal: row)), index: 1)
    #expect(try match(second, in: screen) == .none)
  }

  @Test func echoesOfSeveralElementsLeaveThemAmbiguous() throws {
    let screen = Screen(
      N(.cell, children: [N(.button, label: "Card", children: [N(.staticText, label: "Card")])]),
      N(.cell, children: [N(.button, label: "Card", children: [N(.staticText, label: "Card")])]))
    #expect(try refs(of: ElementSelector(label: "Card"), in: screen) == ["e3", "e6"])
  }

  @Test func aTextWithItsOwnIdentifierIsNotAnEcho() throws {
    let screen = Screen(
      N(
        .button, label: "Done",
        children: [N(.staticText, identifier: "done.text", label: "Done")]))
    #expect(try refs(of: ElementSelector(label: "Done"), in: screen) == ["e2", "e3"])
  }

  @Test func anEchoInsideATwinCountsAsTheOuterOne() throws {
    let screen = Screen(
      N(
        .alert, label: "Delete card?",
        children: [
          N(
            .button, identifier: "suc.deleteCancel", label: "Cancel",
            children: [
              N(
                .button, identifier: "suc.deleteCancel", label: "Cancel",
                children: [N(.staticText, label: "Cancel")])
            ])
        ]))
    #expect(try ref(of: ElementSelector(label: "Cancel"), in: screen) == "e3")
    #expect(try ref(of: ElementSelector(role: .staticText, label: "Cancel"), in: screen) == "e5")
  }

  @Test func searchesOnlyTheAppsDescendants() throws {
    let screen = Screen(
      root: N(.application, label: "SampleApp", children: [N(.button, label: "Save")]),
      system: [N(.alert, label: "Save Password?", children: [N(.button, label: "Not Now")])])
    #expect(try match(ElementSelector(label: "SampleApp"), in: screen) == .none)
    #expect(try match(ElementSelector(label: "Not Now"), in: screen) == .none)
    #expect(try ref(of: ElementSelector(label: "Save"), in: screen) == "e2")
  }

  @Test func relationsHoldAgainstAnyMatchingAnchor() throws {
    let screen = Screen(
      N(
        .list, identifier: "pay.list",
        children: [
          N(.cell, children: [N(.staticText, text: "Card A"), N(.button, label: "Edit")]),
          N(.cell, children: [N(.staticText, text: "Card B")]),
        ]),
      N(.button, label: "Edit"))
    let editInACell = try ElementSelector(label: "Edit", relations: [.childOf: .init(role: .cell)])
    #expect(try ref(of: editInACell, in: screen) == "e5")
    let editInTheList = try ElementSelector(
      label: "Edit", relations: [.childOf: .init(identifier: "pay.list")])
    #expect(try ref(of: editInTheList, in: screen) == "e5")
    let cardB = try ElementSelector(
      role: .cell, relations: [.containsChild: .init(text: "Card B")])
    #expect(try ref(of: cardB, in: screen) == "e6")
    let cellsWithText = try ElementSelector(
      role: .cell, relations: [.containsChild: .init(role: .staticText)])
    #expect(try refs(of: cellsWithText, in: screen) == ["e3", "e6"])
  }

  @Test func anEditInEachCellIsAmbiguous() throws {
    let screen = Screen(
      N(.cell, children: [N(.button, label: "Edit")]),
      N(.cell, children: [N(.button, label: "Edit")]))
    let editInACell = try ElementSelector(label: "Edit", relations: [.childOf: .init(role: .cell)])
    #expect(try refs(of: editInACell, in: screen) == ["e3", "e5"])
  }

  @Test func belowAndAboveMeanEntirely() throws {
    let screen = Screen(
      N(.staticText, text: "Email", frame: Rect(x: 0, y: 100, width: 300, height: 20)),
      N(.textField, frame: Rect(x: 0, y: 120, width: 300, height: 44)),
      N(.staticText, text: "Password", frame: Rect(x: 0, y: 170, width: 300, height: 20)),
      N(.textField, frame: Rect(x: 0, y: 190, width: 300, height: 44)),
      N(.staticText, text: "Overlapping", frame: Rect(x: 0, y: 110, width: 300, height: 20)))
    let field = { (relation: ElementSelector.Relation, anchor: ElementSelector) in
      try ElementSelector(role: .textField, relations: [relation: anchor])
    }
    #expect(try refs(of: field(.below, .init(text: "Email")), in: screen) == ["e3", "e5"])
    #expect(try ref(of: field(.below, .init(text: "Password")), in: screen) == "e5")
    #expect(try ref(of: field(.above, .init(text: "Password")), in: screen) == "e3")
    let belowOverlapping = try ElementSelector(
      text: "Email", relations: [.below: .init(text: "Overlapping")])
    #expect(try match(belowOverlapping, in: screen) == .none)
  }

  @Test func aTargetFallsBackInOrder() throws {
    let screen = Screen(
      N(.button, label: "Continue"), N(.cell, label: "Card"), N(.cell, label: "Card"))
    let byID = try ElementSelector(identifier: "signIn.continue")
    let byLabel = try ElementSelector(role: .button, label: "Continue")
    let cards = try ElementSelector(label: "Card")

    let primary = try matcher.match(Step.Target(byLabel, fallbacks: [byID]), in: screen.snapshot)
    #expect(primary.source == .selector)
    let drifted = try matcher.match(Step.Target(byID, fallbacks: [byLabel]), in: screen.snapshot)
    #expect(drifted.source == .fallback(0))
    #expect(drifted.match.ref == "e2")
    let skipsAmbiguous = try matcher.match(
      Step.Target(cards, fallbacks: [byID, byLabel]), in: screen.snapshot)
    #expect(skipsAmbiguous.source == .fallback(1))
  }

  @Test func aMissReportsTheFirstAmbiguousResult() throws {
    let screen = Screen(N(.cell, label: "Card"), N(.cell, label: "Card"))
    let byID = try ElementSelector(identifier: "pay.card")
    let cards = try ElementSelector(label: "Card")
    let ambiguousFallback = try matcher.match(
      Step.Target(byID, fallbacks: [byID, cards]), in: screen.snapshot)
    #expect(ambiguousFallback.source == .fallback(1))
    #expect(ambiguousFallback.match.refs == ["e2", "e3"])
    let nothing = try matcher.match(Step.Target(byID, fallbacks: [byID]), in: screen.snapshot)
    #expect(nothing.source == .selector)
    #expect(nothing.match == .none)
  }

  @Test func refusesAPointSelector() throws {
    let error = #expect(throws: CrampetError.self) {
      try matcher.match(ElementSelector(point: Point(x: 0.5, y: 0.5)), in: Screen().snapshot)
    }
    #expect(error?.code == .invalidArguments)
  }

  // MARK: - Helpers

  private func match(_ selector: ElementSelector, in screen: Screen) throws
    -> SelectorMatcher.Match
  {
    try matcher.match(selector, in: screen.snapshot)
  }

  /// The ref of the one match, or `nil`.
  private func ref(of selector: ElementSelector, in screen: Screen) throws -> String? {
    try match(selector, in: screen).ref
  }

  /// The refs of an ambiguous match.
  private func refs(of selector: ElementSelector, in screen: Screen) throws -> [String] {
    try match(selector, in: screen).refs
  }
}

extension SelectorMatcher.Match {
  fileprivate var ref: String? {
    if case .one(let node) = self { node.ref.rawValue } else { nil }
  }

  fileprivate var refs: [String] {
    if case .ambiguous(let nodes) = self { nodes.map(\.ref.rawValue) } else { [] }
  }
}

extension ElementSelector.TextMatch: ExpressibleByStringLiteral {
  public init(stringLiteral value: String) {
    self = .equals(Template(literal: value))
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
      takenAt: .now)
  }
}

/// A node to build, without a ref yet.
private struct N {
  let role: Role
  let identifier: String?
  let label: String?
  let text: String?
  let value: String?
  let frame: Rect
  let children: [N]

  init(
    _ role: Role, identifier: String? = nil, label: String? = nil, text: String? = nil,
    value: String? = nil, frame: Rect = Rect(x: 0, y: 100, width: 300, height: 44),
    children: [N] = []
  ) {
    self.role = role
    self.identifier = identifier
    self.label = label
    self.text = text
    self.value = value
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
      text: text, value: value, frame: frame, children: nodes)
  }
}

/// The elements closest to a selector that matched nothing, for a reader of a divergence.
struct SelectorMatcherNearestTests {
  private let matcher = SelectorMatcher { variable in
    switch variable {
    case .value("CARD"): "Delete card"
    default: throw CrampetError(code: .invalidArguments, message: "no \(variable)")
    }
  }

  @Test func ranksTheAlertsButtonsByHowCloseTheirLabelsAre() throws {
    let screen = Screen(
      root: N(.application, children: [N(.button, label: "Delete card")]),
      system: [
        N(
          .alert, label: "Delete card?",
          children: [N(.button, label: "Cancel"), N(.button, label: "Delete card")])
      ])

    let nearest = try matcher.nearest(
      to: ElementSelector(role: .button, label: "Delete"), in: screen.snapshot)

    #expect(nearest.map(\.node.ref.rawValue) == ["e2", "e5", "e3"])
    #expect(
      nearest[0].likenesses == [
        SelectorMatcher.Likeness(key: .label, kind: .contains),
        SelectorMatcher.Likeness(key: nil, kind: .role),
      ])
    #expect(nearest[2].likenesses == [SelectorMatcher.Likeness(key: .label, kind: .contains)])
  }

  @Test func comparesEveryKeyAfterNormalising() throws {
    let screen = Screen(
      N(.textField, identifier: "signIn.email"), N(.staticText, text: "Sign  in"),
      N(.button, label: "Continue to Pay"), N(.image, label: "Logo"))

    #expect(
      try matcher.nearest(to: ElementSelector(identifier: "signIn.emailField"), in: screen.snapshot)
        .map(\.likenesses) == [[SelectorMatcher.Likeness(key: .identifier, kind: .containedIn)]])
    #expect(
      try matcher.nearest(to: ElementSelector(text: "Sign in"), in: screen.snapshot)
        .map(\.likenesses) == [[SelectorMatcher.Likeness(key: .text, kind: .equal)]])
    #expect(
      try matcher.nearest(to: ElementSelector(label: "pay now"), in: screen.snapshot)
        .map(\.likenesses) == [[SelectorMatcher.Likeness(key: .label, kind: .sharesWord)]])
  }

  @Test func resolvesVariablesAndSkipsTheOnesItCantGive() throws {
    let screen = Screen(N(.button, label: "Delete card"))

    let known = try matcher.nearest(
      to: ElementSelector(label: .equals(try Template("${vars.CARD}"))), in: screen.snapshot)
    let unknown = try matcher.nearest(
      to: ElementSelector(label: .equals(try Template("${vars.OTHER}"))), in: screen.snapshot)

    #expect(known.map(\.likenesses) == [[SelectorMatcher.Likeness(key: .label, kind: .equal)]])
    #expect(unknown.isEmpty)
  }

  @Test func keepsTheLimitAndTreeOrderAmongEquals() throws {
    let screen = Screen(
      N(.button, label: "Pay"), N(.button, label: "Pay"), N(.button, label: "Pay"),
      N(.button, label: "Pay"))

    let nearest = try matcher.nearest(to: ElementSelector(label: "Pay now"), in: screen.snapshot)

    #expect(nearest.map(\.node.ref.rawValue) == ["e2", "e3", "e4"])
  }

  @Test func anElementSharingOnlyTheRoleIsntNear() throws {
    let screen = Screen(N(.button, label: "Cancel"))

    #expect(
      try matcher.nearest(to: ElementSelector(role: .button, label: "Delete"), in: screen.snapshot)
        .isEmpty)
  }
}
