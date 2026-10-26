import CrampetPrimitives
import Testing

@testable import CrampetFlows

struct ElementSelectorGradeTests {
  private static func text(_ string: String) -> ElementSelector.TextMatch {
    .equals(Template(literal: string))
  }

  @Test func gradesFollowTheFormat() throws {
    let child = try ElementSelector(identifier: Self.text("list"))
    let cases: [(ElementSelector, ElementSelector.Grade)] = [
      (try ElementSelector(identifier: Self.text("a")), .a),
      (try ElementSelector(identifier: Self.text("a"), role: .button), .a),
      (try ElementSelector(role: .button, label: Self.text("Continue")), .b),
      (try ElementSelector(role: .cell, text: Self.text("Row")), .b),
      (try ElementSelector(label: Self.text("Continue")), .c),
      (try ElementSelector(text: Self.text("Row"), relations: [.childOf: child]), .c),
      (try ElementSelector(value: Self.text("On")), .c),
      (try ElementSelector(role: .cell, index: 2, relations: [.childOf: child]), .d),
      (try ElementSelector(role: .button), .d),
      (try ElementSelector(identifier: Self.text("a"), index: 1), .d),
      (try ElementSelector(point: Point(x: 0.1, y: 0.9)), .f),
      // contains/matches lower the grade by one (D16)
      (try ElementSelector(identifier: .contains(Template(literal: "suc."))), .b),
      (try ElementSelector(role: .staticText, text: try .matching("^Card \\d+$")), .c),
      (try ElementSelector(label: .contains(Template(literal: "card"))), .d),
      (try ElementSelector(label: .contains(Template(literal: "card")), index: 0), .f),
    ]
    for (selector, grade) in cases {
      #expect(selector.grade == grade, "\(selector)")
    }
    #expect(ElementSelector.Grade.a < .b && ElementSelector.Grade.d < .f)
  }

  @Test func aFlowsWeakestGradeIsItsWorstSteps() throws {
    func flow(_ selectors: [ElementSelector]) throws -> Flow {
      try Flow(
        id: "a.b", name: "Name", intent: "Intent",
        steps: selectors.enumerated().map { index, selector in
          try Step(
            id: Step.ID(rawValue: "s\(index)"), intent: "Tap",
            action: .tapOn(Step.Target(selector)))
        } + [Step(id: "end", intent: "Hide", action: .hideKeyboard)])
    }
    let byID = try ElementSelector(identifier: Self.text("go"))
    let byLabel = try ElementSelector(label: Self.text("Go"))

    #expect(try flow([byID, byLabel]).weakestSelectorGrade == .c)
    #expect(try flow([byID]).weakestSelectorGrade == .a)
    #expect(try flow([]).weakestSelectorGrade == nil)
  }

  @Test func onlyActionsOnAnElementHaveATarget() throws {
    let selector = try ElementSelector(identifier: Self.text("go"))
    let target = Step.Target(selector, fallbacks: [try ElementSelector(label: Self.text("Go"))])

    #expect(Step.Action.tapOn(target).target == target)
    #expect(Step.Action.tapOn(target).selector == selector)
    #expect(Step.Action.assertVisible(selector).target == nil)
    #expect(Step.Action.assertVisible(selector).selector == selector)
    #expect(Step.Action.hideKeyboard.selector == nil)
  }
}

struct TemplateTests {
  @Test(arguments: [
    ("plain", [Template.Part.literal("plain")]),
    ("", []),
    ("${vars.EMAIL}", [.variable(.value("EMAIL"))]),
    (
      "test+${run.id}@example.com",
      [.literal("test+"), .variable(.runID), .literal("@example.com")]
    ),
    ("${run.timestamp}${platform}", [.variable(.runTimestamp), .variable(.platform)]),
    ("${secrets.PIN}", [.variable(.secret("PIN"))]),
    ("$4.99", [.literal("$4.99")]),
    ("$$", [.literal("$")]),
    ("$${vars.X}", [.literal("${vars.X}")]),
    ("cost: $", [.literal("cost: $")]),
    ("$$${vars.X}", [.literal("$"), .variable(.value("X"))]),
  ])
  func parses(_ string: String, _ parts: [Template.Part]) throws {
    let template = try Template(string)
    #expect(template.parts == parts)
    #expect(try Template(template.description) == template, "\(template.description)")
  }

  @Test func writesEscapesOnlyWhereNeeded() throws {
    #expect(try Template("$4.99").description == "$4.99")
    #expect(try Template("$$${vars.X}").description == "$$${vars.X}")
    #expect(Template(literal: "${not a var}").description == "$${not a var}")
    #expect(Template(literal: "$$").description == "$$$")
    #expect(try Template("$$$") == Template(literal: "$$"))
  }

  @Test(arguments: ["${vars}", "${vars.}", "${vars.1X}", "${env.X}", "${run}", "${vars.X", "${}"])
  func refuses(_ string: String) {
    #expect(throws: CrampetError.self) { try Template(string) }
  }

  @Test func resolves() throws {
    let template = try Template("qa+${run.id}@${vars.DOMAIN}")
    let resolved = template.resolved { variable in
      switch variable {
      case .runID: "42"
      case .value("DOMAIN"): "example.com"
      default: "?"
      }
    }
    #expect(resolved == "qa+42@example.com")
    #expect(!template.containsSecret)
    #expect(try Template("${secrets.X}").containsSecret)
  }
}

struct FlowVariableNamesTests {
  @Test func aFlowNamesTheVariablesItsOwnStepsUse() throws {
    let flow = try Flow(
      yaml: """
        crampet: 0
        id: auth.sign-in
        name: Sign in
        intent: Sign in
        preconditions:
          launchApp:
            arguments: ["-host", "${vars.API_HOST}"]
        steps:
          - id: s1
            intent: Email
            inputText:
              selector: { id: "email" }
              text: "${vars.EMAIL}"
          - id: s2
            intent: Password
            inputText:
              selector: { id: "password" }
              text: "${secrets.PASSWORD}"
          - id: s3
            intent: Email again
            inputText:
              selector: { id: "email" }
              text: "${vars.EMAIL} at ${run.id}"

        """)

    #expect(flow.valueNames == ["API_HOST", "EMAIL"])
    #expect(flow.secretNames == ["PASSWORD"])
  }
}
