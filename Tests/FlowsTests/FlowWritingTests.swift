import CrampetPrimitives
import Testing

@testable import CrampetFlows

struct FlowWritingTests {
  /// The fixture flow is in canonical form: reading and writing it gives the same bytes.
  @Test func writesTheFixtureFlowBackUnchanged() throws {
    let text = try FixtureFlows.signInText()
    #expect(try Flow(yaml: text).yaml == text)
  }

  /// However a flow is laid out, it reads back as the same flow and has one canonical text.
  @Test func canonicalisesLayout() throws {
    let messy = try Flow(
      yaml: """
        crampet: 0
        name: 'Sign in'
        id: auth.login
        intent: >-
          Sign in
          quickly
        steps:
        - intent: Submit
          id: s1
          tapOn:
            fallbacks:
            - {label: Continue}
            selector:
              role: button
              label: "Continue"
        - {id: s2, intent: Type, inputText: {text: 'x', mode: replace}}
        """)
    #expect(
      messy.yaml == """
        crampet: 0
        id: auth.login
        name: Sign in
        intent: Sign in quickly
        steps:
          - id: s1
            intent: Submit
            tapOn:
              selector: { role: button, label: "Continue" }
              fallbacks: [{ label: "Continue" }]
          - id: s2
            intent: Type
            inputText:
              text: "x"

        """)
    #expect(try Flow(yaml: messy.yaml) == messy)
  }

  /// Everything the reader accepts survives a write and a read.
  @Test func roundTripsEveryCoreAction() throws {
    let flow = try Flow(
      id: "pay.card", name: "yes", intent: "Pay: then check", tags: ["smoke", "has,comma"],
      environments: ["staging"],
      preconditions: Flow.Preconditions(
        launchApp: try AppLaunch(
          clearState: true, arguments: [try Template("-crampetTestMode")],
          environment: ["TOKEN": try Template("${secrets.TOKEN}"), "A": Template(literal: "1")]),
        permissions: [.photos: .notDetermined, .camera: .granted], systemPrompts: .show),
      steps: [
        try Step(
          id: "s1", intent: "Find the card",
          action: .scrollUntilVisible(
            try Step.ScrollUntilVisible(
              Step.Target(
                try ElementSelector(
                  role: .cell, index: 2,
                  relations: [
                    .below(try ElementSelector(text: .contains(Template("Cards")))),
                    .childOf(try ElementSelector(identifier: .equals(Template("pay.list")))),
                  ])), direction: .left, maxScrolls: 3))),
        try Step(
          id: "s2", intent: "Tap it",
          action: .tapOn(Step.Target(try ElementSelector(point: Point(x: 0.5, y: 0.82)))),
          isOptional: true, timeout: .milliseconds(1500), note: "Line one\nline \"two\""),
        try Step(
          id: "s3", intent: "Type the price",
          action: .inputText(
            Step.InputText(into: nil, text: try Template("$4.99 and $${literal}"), mode: .append))),
        try Step(id: "s4", intent: "Close the keyboard", action: .hideKeyboard),
        try Step(
          id: "s5", intent: "Wait",
          action: .waitFor(Step.WaitFor(try ElementSelector(role: .indicator), state: .absent))),
        try Step(
          id: "s6", intent: "Total",
          action: .assertText(
            try Step.AssertText(
              try ElementSelector(value: .matches("x")), try .matching(#"^\$\d+$"#))),
          isLocked: true),
        try Step(id: "s7", intent: "Accept", action: .handleAlert(.accept)),
        try Step(id: "s8", intent: "Dismiss", action: .handleAlert(.dismiss)),
        try Step(id: "s9", intent: "Delete", action: .handleAlert(.tap("Delete"))),
        try Step(
          id: "s10", intent: "Sign in",
          action: .runFlow(
            try Step.RunFlow("auth.login", vars: ["USER": try Template("qa+${run.id}")]))),
        try Step(id: "s11", intent: "Relaunch", action: .launchApp(try AppLaunch())),
        try Step(
          id: "s12", intent: "Gone",
          action: .assertNotVisible(try ElementSelector(label: .equals(Template(literal: "on"))))),
      ])

    let text = flow.yaml
    #expect(try Flow(yaml: text) == flow, "\(text)")
    #expect(text.contains("name: \"yes\""))
    #expect(text.contains("intent: \"Pay: then check\""))
    #expect(text.contains("tags: [smoke, \"has,comma\"]"))
    #expect(text.contains("permissions: { camera: allow, photos: reset }"))
    #expect(text.contains("  systemPrompts: show\n"))
    #expect(text.contains("environment: { A: \"1\", TOKEN: \"${secrets.TOKEN}\" }"))
    #expect(
      text.contains(
        #"selector: { role: cell, index: 2, childOf: { id: "pay.list" }, below: { text: { contains: "Cards" } } }"#
      ))
    #expect(text.contains("selector: { point: { x: 0.5, y: 0.82 } }"))
    #expect(text.contains(#"note: "Line one\nline \"two\"""#))
    #expect(text.contains(#"text: "$4.99 and $${literal}""#))
    #expect(text.contains("launchApp: {}"))
    #expect(text.contains("hideKeyboard: {}"))
  }

  /// A heal proposal is superseded when its base flow's canonical text differs from the current
  /// one (D23), so layout must not change the text and content must.
  @Test func canonicalFormFollowsContentNotLayout() throws {
    let text = try FixtureFlows.signInText()
    let flow = try Flow(yaml: text)
    let relaidOut = try Flow(
      yaml: text.replacing(
        "selector: { id: \"settings.signOut\" }",
        with: "selector:\n        id: 'settings.signOut'"))
    let edited = try Flow(
      yaml: text.replacing("settings.signOut", with: "settings.logOut"))

    #expect(relaidOut.yaml == flow.yaml)
    #expect(edited.yaml != flow.yaml)
  }
}
