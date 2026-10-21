import CrampetPrimitives
import Foundation
import Testing

@testable import CrampetFlows

/// The fixture's first flow: spike S5's journey (docs/04-flow-format.md, M1's runner target).
enum FixtureFlows {
  static let directory = URL(filePath: #filePath)
    .deletingLastPathComponent().deletingLastPathComponent().deletingLastPathComponent()
    .deletingLastPathComponent().deletingLastPathComponent()
    .appending(path: "fixtures/sample-ios-app/.crampet/flows", directoryHint: .isDirectory)

  static let signInPath = directory.appending(path: "auth/sign-in-open-settings.flow.yaml")

  static func signInText() throws -> String {
    try String(contentsOf: signInPath, encoding: .utf8)
  }
}

struct FlowReadingTests {
  @Test func readsTheFixtureFlow() throws {
    let flow = try Flow(yaml: try FixtureFlows.signInText())

    #expect(flow.id == "auth.sign-in-open-settings")
    #expect(flow.tags == ["smoke", "auth"])
    #expect(flow.environments.isEmpty)
    #expect(flow.preconditions.launchApp?.clearState == true)
    #expect(
      flow.preconditions.launchApp?.arguments.map(\.description)
        == ["-crampetTestMode", "-crampetDisableAnimations"])
    #expect(flow.steps.map(\.id.rawValue) == ["s1", "s2", "s3", "s4", "s5", "s6"])
    #expect(flow.steps.map(\.grade) == [.a, .a, .a, .b, .b, .a])
    #expect(flow.steps.filter(\.isLocked).map(\.id) == ["s6"])

    guard case .tapOn(let signIn) = flow.steps[0].action else {
      Issue.record("s1 isn't tapOn")
      return
    }
    #expect(
      signIn.selector == (try ElementSelector(identifier: .equals(Template("welcome.signIn")))))
    #expect(
      signIn.fallbacks == [try ElementSelector(role: .button, label: .equals(Template("Sign in")))])

    guard case .inputText(let password) = flow.steps[2].action else {
      Issue.record("s3 isn't inputText")
      return
    }
    #expect(password.text.parts == [.variable(.secret("TEST_USER_PASSWORD"))])
    #expect(password.mode == .replace)
  }

  @Test func readsEveryCoreAction() throws {
    let flow = try Flow(
      yaml: """
        crampet: 0
        id: everything
        name: Every core action
        intent: Exercise the reader
        env: [staging]
        preconditions:
          launchApp: {}
          permissions: { notifications: deny, camera: allow }
        steps:
          - id: relaunch
            intent: Relaunch with an API URL
            launchApp:
              environment: { API_URL: "https://staging.example.com", TOKEN: "${secrets.API_TOKEN}" }
          - id: type
            intent: Append to the focused field
            inputText:
              text: "more"
              mode: append
          - id: keyboard
            intent: Hide the keyboard
            hideKeyboard: {}
          - id: scroll
            intent: Find row 27
            scrollUntilVisible:
              selector: { text: "Row 27", childOf: { id: "list" } }
              direction: up
              maxScrolls: 30
          - id: spinner
            intent: Loading finishes
            waitFor:
              selector: { role: indicator }
              state: absent
            timeoutMs: 20000
          - id: gone
            intent: The error is gone
            assertNotVisible:
              selector: { id: "error" }
          - id: total
            intent: The total is shown
            assertText:
              selector: { id: "total" }
              matches: "^\\\\$\\\\d+\\\\.\\\\d{2}$"
          - id: delete
            intent: Confirm the deletion
            handleAlert:
              action: tap
              button: "Delete"
          - id: login
            intent: Be signed in
            runFlow:
              ref: auth.login
              vars: { USER: "qa+${run.id}@example.com" }
            optional: false
            note: plain note, with a comma
        """)

    #expect(flow.environments == ["staging"])
    #expect(flow.preconditions.permissions == [.notifications: .denied, .camera: .granted])
    #expect(flow.preconditions.launchApp == (try AppLaunch()))
    #expect(
      flow.steps.map(\.action.kind) == [
        .launchApp, .inputText, .hideKeyboard, .scrollUntilVisible, .waitFor, .assertNotVisible,
        .assertText, .handleAlert, .runFlow,
      ])
    #expect(flow[step: "spinner"]?.timeout == .seconds(20))
    #expect(flow[step: "delete"]?.action == .handleAlert(.tap("Delete")))
    if case .assertText(let total) = flow[step: "total"]?.action {
      #expect(total.expected == .matches(#"^\$\d+\.\d{2}$"#))
    } else {
      Issue.record("total isn't assertText")
    }
    if case .scrollUntilVisible(let scroll) = flow[step: "scroll"]?.action {
      #expect(scroll.direction == .up)
      #expect(scroll.maxScrolls == 30)
      #expect(Array(scroll.target.selector.relations.keys) == [.childOf])
      #expect(scroll.target.selector.grade == .c)
    } else {
      Issue.record("scroll isn't scrollUntilVisible")
    }
    #expect(flow[step: "login"]?.note == "plain note, with a comma")
  }

  /// Each invalid flow is refused with `FLOW_INVALID` and a message naming the place.
  @Test(arguments: [
    // Strictness (D17)
    (
      "crampet: 1\nid: a\nname: n\nintent: i\nsteps: []",
      "flow:1:10: This Crampet reads flow format 0, not 1"
    ),
    (minimal(extra: "timeoutMS: 5"), "flow:9:5: step s1: Unknown key `timeoutMS` in a step"),
    (minimal(extra: "longPressOn: {}"), "flow:9:5: step s1: `longPressOn` isn't supported yet"),
    (minimal(top: "meta: {}"), "flow:5:1: `meta` isn't supported yet"),
    (
      minimal(top: "preconditions: { systemPrompts: hide }"),
      "`hide` isn't a systemPrompts setting"
    ),
    (minimal(selector: "{ id: \"x\" }, ios: { id: \"y\" }"), "step s1: `ios` isn't supported yet"),
    (
      minimal(extra: "hideKeyboard: {}"),
      "step s1: The step has 2 actions (`tapOn`, `hideKeyboard`)"
    ),
    (minimal(top: "id: again"), "`id` appears twice in the same mapping"),
    (minimal(selector: "{ role: buton }"), "flow:9:32: step s1: `buton` isn't a role"),
    (minimal(extra: "optional: yes"), "step s1: Expected `true` or `false`, found `yes`"),
    (minimal(selector: "\"welcome\""), "step s1: Expected a mapping for a selector, found text"),
    (minimal(selector: "~"), "step s1: Expected a mapping for a selector, found nothing"),
    // Invariants
    (minimal(selector: "{}"), "step s1: A selector needs at least one key"),
    (minimal(selector: "{ point: { x: 0.5, y: 2 } }"), "`point` is normalised"),
    (
      minimal(selector: "{ id: \"a\", point: { x: 0.5, y: 0.5 } }"),
      "A `point` selector can't have other keys"
    ),
    (minimal(selector: "{ label: \"${secrets.PIN}\" }"), "A selector can't use ${secrets.…}"),
    (minimal(selector: "{ label: \"${env.PIN}\" }"), "`${env.PIN}` isn't a variable"),
    (minimal(selector: "{ text: { matches: \"(\" } }"), "isn't a valid regular expression"),
    (
      minimal(selector: "{ text: { contains: \"a\", matches: \"b\" } }"),
      "a text match needs exactly one of"
    ),
    (
      minimal(extra: "locked: true\n    optional: true"), "step s1: A locked step can't be optional"
    ),
    (minimal(extra: "timeoutMs: 0"), "step s1: `timeoutMs` must be more than 0"),
    (
      minimal(extra: "", step2: "- id: s1\n    intent: again\n    hideKeyboard: {}"),
      "Two steps have the id `s1`"
    ),
    (minimal(top: "tags: [a, a]"), "`a` is in `tags` twice"),
    (
      minimal(top: "name: \"\"").replacing("name: Name\n", with: ""),
      "A flow needs a `name`"
    ),
  ])
  func refuses(_ yaml: String, _ message: String) {
    do {
      _ = try Flow(yaml: yaml)
      Issue.record("Read an invalid flow; expected: \(message)")
    } catch let error as CrampetError {
      #expect(error.code == .flowInvalid)
      #expect(error.message.contains(message), "\(error.message)")
    } catch {
      Issue.record("Unexpected error \(error)")
    }
  }

  @Test func namesTheSourceFile() {
    #expect {
      try Flow(yaml: minimal(extra: "nope: 1"), source: "auth/login.flow.yaml")
    } throws: { error in
      (error as? CrampetError)?.message.hasPrefix("auth/login.flow.yaml:9:5: step s1:") == true
    }
  }

  @Test func refusesAssertionsThatCantFail() {
    #expect(throws: CrampetError.self) {
      try Flow(
        yaml: """
          crampet: 0
          id: a
          name: Name
          intent: Intent
          steps:
            - id: s1
              intent: Maybe visible
              assertVisible:
                selector: { id: "x" }
              optional: true
          """)
    }
  }
}

/// A valid one-step flow, with `top` on line 5, `extra` on line 9 (inside step s1, before its
/// action), `selector` as s1's selector and `step2` as a second step.
private func minimal(
  top: String = "", selector: String = "{ id: \"welcome.signIn\" }", extra: String = "",
  step2: String = ""
) -> String {
  """
  crampet: 0
  id: auth.login
  name: Name
  intent: Intent
  \(top)
  steps:
    - id: s1
      intent: Tap it
      \(extra.isEmpty ? "" : extra + "\n    ")tapOn: { selector: \(selector) }
    \(step2)
  """
}
