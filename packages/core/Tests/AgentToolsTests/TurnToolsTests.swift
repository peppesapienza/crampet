import CrampetAgentTools
import CrampetAuthoring
import CrampetDevice
import CrampetDeviceTestSupport
import CrampetFlows
import CrampetPrimitives
import CrampetProjects
import Foundation
import Synchronization
import Testing

/// `mark_step`, `ask_user` and `finish` (#25): what they record, and how the host learns the way a
/// turn ended.
struct TurnToolsTests {
  private typealias Element = ScriptedDriver.Element

  private let home = [
    Element(.staticText, "StaticText", identifier: "home.greeting", label: "Hello, Ada"),
    Element(.button, "Button", label: "Settings"),
  ]

  private func finishes(_ traced: TracedTools) -> [InteractionTrace.Finish] {
    traced.recorder.trace.entries.compactMap {
      if case .finish(let finish) = $0 { finish } else { nil }
    }
  }

  @Test func finishResolvesItsAssertionsOnTheLatestScreen() async throws {
    let traced = TracedTools(NavigationDriver(screens: [home]))
    let screen = try await traced.screen()
    let greeting = try screen.ref("home.greeting")
    let settings = try screen.ref("Settings")

    let output = try await traced.call(
      "finish",
      #"""
      {"summary":"Signed in.","assertions":[\#
      {"intent":"Home greets the user","ref":"\#(greeting)","check":"text","text":"Hello, Ada"},\#
      {"intent":"Settings is there","ref":"\#(settings)","check":"visible"}]}
      """#)
    #expect(!output.isError)

    let finish = try #require(finishes(traced).only)
    #expect(finish.summary == "Signed in.")
    #expect(finish.assertions.map(\.intent) == ["Home greets the user", "Settings is there"])
    #expect(finish.assertions.map(\.check) == [.text(equals: "Hello, Ada"), .visible])
    #expect(finish.assertions[0].target.fingerprint.identifier == "home.greeting")
    #expect(finish.assertions.allSatisfy { $0.target.screen == screen })
    #expect(
      traced.tools.takeTurnEnd()
        == .finished(
          summary: "Signed in.", assertions: ["Home greets the user", "Settings is there"]))
    #expect(traced.tools.takeTurnEnd() == nil, "the next turn starts with none")
  }

  @Test func refusesAssertionsItCantResolveSoTheAgentCanFinishAgain() async throws {
    let traced = TracedTools(NavigationDriver(screens: [home]))
    let greeting = try await traced.screen().ref("home.greeting")

    for (assertion, error) in [
      (#"{"intent":"Gone","ref":"e99","check":"visible"}"#, "e99 isn't on the latest screen"),
      (#"{"intent":"Greets","ref":"\#(greeting)","check":"text"}"#, "has no `text`"),
    ] {
      let output = try await traced.call(
        "finish", #"{"summary":"Done.","assertions":[\#(assertion)]}"#)
      #expect(output.isError)
      #expect(output.text.contains(error))
    }
    #expect(finishes(traced).isEmpty)
    #expect(traced.tools.takeTurnEnd() == nil)

    try await traced.call(
      "finish",
      #"{"summary":"Done.","assertions":[{"intent":"Greets","ref":"\#(greeting)","check":"visible"}]}"#
    )
    #expect(finishes(traced).map(\.summary) == ["Done."])
    #expect(traced.tools.takeTurnEnd() == .finished(summary: "Done.", assertions: ["Greets"]))
  }

  @Test func refusesAnAssertionOnASystemSurface() async throws {
    let driver = ScriptedDriver(
      screens: [home], system: [Element(.button, "Button", label: "Allow")])
    let traced = TracedTools(driver)
    let allow = try await traced.screen().ref("Allow")
    let output = try await traced.call(
      "finish",
      #"{"summary":"Done.","assertions":[{"intent":"A","ref":"\#(allow)","check":"visible"}]}"#)
    #expect(output.isError)
    #expect(output.text.contains("system surface"))
  }

  @Test func askUserEndsTheTurnOnItsQuestion() async throws {
    let traced = TracedTools(NavigationDriver(screens: [home]))
    let output = try await traced.call("ask_user", #"{"question":"Delete the account?"}"#)
    #expect(output.text == "Asked. End your turn now.")
    #expect(traced.tools.takeTurnEnd() == .asked(question: "Delete the account?"))
    #expect(traced.tools.takeTurnEnd() == nil)
    guard case .note(_, "Delete the account?")? = traced.recorder.trace.entries.only else {
      Issue.record("Not the question: \(traced.recorder.trace.entries)")
      return
    }

    // The last of the turn's ends counts.
    try await traced.call("finish", #"{"summary":"Stopped."}"#)
    try await traced.call("ask_user", #"{"question":"Go on?"}"#)
    #expect(traced.tools.takeTurnEnd() == .asked(question: "Go on?"))
  }

  @Test func aNewTurnForgetsWhatTheLastOneLeft() async throws {
    let traced = TracedTools(
      NavigationDriver(screens: [home]), dangerousLabels: DangerousLabels(["Settings"]))
    let settings = try await traced.screen().ref("Settings")
    let refused = try await traced.call("tap", #"{"ref":"\#(settings)"}"#)
    #expect(refused.text.contains("CONFIRMATION_REQUIRED"))
    try await traced.call("ask_user", #"{"question":"Delete the account?"}"#)

    traced.tools.beginTurn()
    #expect(traced.tools.takeTurnEnd() == nil)
    #expect(traced.tools.dangerousLabels.takeRefused().isEmpty)
  }

  @Test func turnsEndWithoutARecorderToo() async throws {
    let tools = DeviceTools(session: DeviceSession(NavigationDriver(screens: [home])))
    let finish = try #require(try tools.tools().first { $0.name == "finish" })
    _ = try await finish.call(arguments: #"{"summary":"Done."}"#)
    #expect(tools.takeTurnEnd() == .finished(summary: "Done.", assertions: []))
  }

  @Test func markStepRecordsABoundary() async throws {
    let traced = TracedTools(NavigationDriver(screens: [home]))
    let output = try await traced.call("mark_step", #"{"intent":"Open the sign-in screen"}"#)
    #expect(!output.isError)
    guard case .stepBoundary(_, "Open the sign-in screen")? = traced.recorder.trace.entries.only
    else {
      Issue.record("Not the boundary: \(traced.recorder.trace.entries)")
      return
    }
    #expect(traced.tools.takeTurnEnd() == nil, "a step isn't the turn's end")
  }

  /// Spike S5's journey on a fixture-like sign-in screen, through the tools and then synthesis:
  /// the trace the tools record is one the `Synthesizer` drafts the expected flow from.
  @Test func aRecordedSignInSynthesizesIntoItsFlow() async throws {
    let traced = TracedTools(SignInDriver(), secrets: Secrets())
    let signIn = try await traced.screen()
    let (email, password) = (try signIn.ref("signIn.email"), try signIn.ref("signIn.password"))

    try await traced.call("fill", #"{"ref":"\#(email)","text":"ada@example.com"}"#)
    try await traced.call(
      "fill_secret", #"{"ref":"\#(password)","name":"TEST_USER_PASSWORD"}"#)
    try await traced.call("mark_step", #"{"intent":"Enter the test user's credentials"}"#)
    try await traced.call("tap", #"{"ref":"\#(try signIn.ref("Continue"))"}"#)
    try await traced.call("mark_step", #"{"intent":"Submit the sign-in form"}"#)
    let greeting = try await traced.screen().ref("home.greeting")
    try await traced.call(
      "finish",
      #"""
      {"summary":"Signed in; Home greets Ada.","assertions":[\#
      {"intent":"Home greets the signed-in user","ref":"\#(greeting)","check":"visible"}]}
      """#)

    let json = String(decoding: try JSONEncoder().encode(traced.recorder.trace), as: UTF8.self)
    #expect(!json.contains(Secrets.password))

    let plan = try Plan(
      intents: ["Enter the test user's credentials", "Submit the sign-in form"],
      vars: ["TEST_USER_EMAIL"], secrets: ["TEST_USER_PASSWORD"])
    let flow = try Synthesizer().draft(
      Synthesizer.Header(id: "auth.sign-in", name: "Sign in", intent: "Sign in with the test user"),
      plan: plan, trace: traced.recorder.trace,
      variables: ["TEST_USER_EMAIL": "ada@example.com"])
    let yaml = flow.yaml
    #expect(
      yaml[try #require(yaml.range(of: "steps:\n")).lowerBound...] == """
        steps:
          - id: s1
            intent: "Enter the test user's credentials: type ${vars.TEST_USER_EMAIL} into “Email”"
            inputText:
              selector: { id: "signIn.email" }
              fallbacks: [{ role: textField, label: "Email" }]
              text: "${vars.TEST_USER_EMAIL}"
          - id: s2
            intent: "Enter the test user's credentials: type ${secrets.TEST_USER_PASSWORD} into “Password”"
            inputText:
              selector: { id: "signIn.password" }
              fallbacks: [{ role: secureTextField, label: "Password" }]
              text: "${secrets.TEST_USER_PASSWORD}"
          - id: s3
            intent: Submit the sign-in form
            tapOn:
              selector: { role: button, label: "Continue" }
          - id: s4
            intent: Home greets the signed-in user
            assertVisible:
              selector: { id: "home.greeting" }

        """)
  }
}

private struct Secrets: SecretProvider {
  static let password = "s3cret-Ada!"

  func secret(_ name: String) async throws -> String {
    guard name == "TEST_USER_PASSWORD" else {
      throw CrampetError(code: .secretNotFound, message: "No secret \(name)")
    }
    return Self.password
  }
}

/// The fixture's sign-in screen, whose fields show what was typed (an unmasked one does), then
/// Home once Continue is tapped.
private final class SignInDriver: ScreenOnlyDriver {
  private struct State {
    var typed: [String: String] = [:]
    var signedIn = false
  }
  private let state = Mutex(State())

  func snapshot(of appID: String, generation: Int, includingSystemSurfaces: Bool) async throws
    -> Snapshot
  {
    let (typed, signedIn) = state.withLock { ($0.typed, $0.signedIn) }
    func field(_ ref: Int, _ role: Role, _ id: String, _ label: String, y: Double) -> ElementNode {
      ElementNode(
        ref: ElementRef(ref), role: role,
        nativeType: role == .textField ? "TextField" : "SecureTextField",
        identifier: id, label: label, value: typed[id],
        frame: Rect(x: 20, y: y, width: 360, height: 44))
    }
    let children =
      if signedIn {
        [
          ElementNode(
            ref: ElementRef(2), role: .staticText, nativeType: "StaticText",
            identifier: "home.greeting", text: "Hello, Ada",
            frame: Rect(x: 20, y: 100, width: 360, height: 30))
        ]
      } else {
        [
          field(2, .textField, "signIn.email", "Email", y: 100),
          field(3, .secureTextField, "signIn.password", "Password", y: 160),
          ElementNode(
            ref: ElementRef(4), role: .button, nativeType: "Button", label: "Continue",
            frame: Rect(x: 20, y: 220, width: 360, height: 44)),
        ]
      }
    return Snapshot(app: children, generation: generation)
  }

  func act(
    _ action: ElementAction, on target: ElementTarget, in appID: String, timeout: Duration
  ) async throws -> ActionOutcome {
    guard case .element(let query, let frame) = target else { throw CancellationError() }
    state.withLock { state in
      switch action {
      case .typeText(let text, _): state.typed[query.identifier ?? ""] = text
      default: state.signedIn = state.signedIn || query.label == "Continue"
      }
    }
    return ActionOutcome(method: .element, resolvedFrame: frame, matches: 1)
  }

  func hideKeyboard(in appID: String) async throws {}
}
