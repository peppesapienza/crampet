import CrampetAuthoring
import CrampetFlows
import CrampetPrimitives
import Testing

typealias State = AuthoringSession.State
typealias Input = AuthoringSession.Input

/// The state machine of docs/03-domain-model.md (D50): every legal transition, every illegal one,
/// and the plan's review.
struct AuthoringSessionTests {
  static let plan = try! Plan(intents: ["Open Settings"], reusedFlows: ["auth.login"])
  static let edited = try! Plan(intents: ["Open Settings", "Turn on Dark Mode"])
  static let report = ExplorationReport(
    summary: "Opened Settings", proposedAssertions: ["Settings shows the user's email"])
  static let error = CrampetError(code: .targetNotFound, message: "No Settings tab")
  static let draft = try! Flow(
    yaml: """
      crampet: 0
      id: settings.open
      name: Open settings
      intent: Open the settings
      steps:
        - id: s1
          intent: Settings shows
          assertVisible: { selector: { id: settings.title } }
      """)

  /// The inputs that reach each state from the start, along the happy path where there is one.
  static func path(to state: State) -> [Input] {
    switch state {
    case .planning: []
    case .awaitingPlanReview: path(to: .planning) + [.planned(plan)]
    case .preparing: path(to: .awaitingPlanReview) + [.approvePlan]
    case .exploring: path(to: .preparing) + [.prepared]
    case .needsInput: path(to: .exploring) + [.asked(question: "Which account?")]
    case .awaitingReview: path(to: .exploring) + [.explored(report)]
    case .synthesizing: path(to: .awaitingReview) + [.approveRecording]
    case .verifying: path(to: .synthesizing) + [.synthesized(draft)]
    case .awaitingSave: path(to: .verifying) + [.verified]
    case .done: path(to: .awaitingSave) + [.saved("settings.open")]
    case .failed: [.fail(error)]
    case .cancelled: [.cancel]
    }
  }

  static func session(
    in state: State,
    maxSynthesisAttempts: Int = AuthoringSession.defaultSynthesisAttempts
  ) throws -> AuthoringSession {
    var (session, _) = try AuthoringSession.start(
      projectID: "p", intent: "Open the settings",
      flows: ["auth.login", "auth.logout"], maxSynthesisAttempts: maxSynthesisAttempts)
    for input in path(to: state) {
      _ = try session.handle(input)
    }
    #expect(session.state == state)
    return session
  }

  struct Transition: Sendable, CustomTestStringConvertible {
    let from: State
    let input: Input
    let to: State
    /// The events before the state change; it's last when the state changes.
    let facts: [AuthoringEvent]

    var testDescription: String { "\(from.rawValue) → \(to.rawValue)" }
  }

  static let transitions: [Transition] =
    [
      Transition(
        from: .planning, input: .planned(plan), to: .awaitingPlanReview,
        facts: [.planProposed(plan)]),
      Transition(
        from: .awaitingPlanReview, input: .editPlan(edited), to: .awaitingPlanReview,
        facts: [.planEdited(edited)]),
      Transition(
        from: .awaitingPlanReview, input: .revisePlan(feedback: "Skip the login"), to: .planning,
        facts: [.planRevisionRequested(feedback: "Skip the login")]),
      Transition(
        from: .awaitingPlanReview, input: .approvePlan, to: .preparing,
        facts: [.planApproved(plan)]),
      Transition(from: .preparing, input: .prepared, to: .exploring, facts: []),
      Transition(
        from: .exploring, input: .asked(question: "Which account?"), to: .needsInput,
        facts: [.questionAsked("Which account?")]),
      Transition(
        from: .needsInput, input: .answer("The test user"), to: .exploring,
        facts: [.questionAnswered("The test user")]),
      Transition(
        from: .exploring, input: .explored(report), to: .awaitingReview,
        facts: [.explorationFinished(report)]),
      Transition(
        from: .awaitingReview, input: .rejectRecording(feedback: "Use the tab bar"),
        to: .exploring, facts: [.recordingRejected(feedback: "Use the tab bar")]),
      Transition(
        from: .awaitingReview, input: .approveRecording, to: .synthesizing,
        facts: [.recordingApproved]),
      Transition(
        from: .synthesizing, input: .synthesized(draft), to: .verifying,
        facts: [.draftSynthesized(draft, attempt: 1)]),
      Transition(
        from: .verifying, input: .verified, to: .awaitingSave, facts: [.verificationPassed]),
      Transition(
        from: .verifying, input: .verificationFailed(error), to: .synthesizing,
        facts: [.verificationFailed(error, attempt: 1)]),
      Transition(
        from: .awaitingSave, input: .saved("settings.open"), to: .done,
        facts: [.flowSaved("settings.open")]),
    ]
    + State.allCases.filter { !$0.isTerminal }.flatMap { state in
      [
        Transition(from: state, input: .fail(error), to: .failed, facts: [.failed(error)]),
        Transition(from: state, input: .cancel, to: .cancelled, facts: []),
      ]
    }

  /// One input of each kind, valid in the state that takes it.
  static let inputs = transitions.map(\.input).reduce(into: [Input]()) { inputs, input in
    if !inputs.contains(input) { inputs.append(input) }
  }

  /// Expects `state` to refuse `input`, unchanged, and returns why.
  @discardableResult
  static func expectRefused(_ input: Input, in state: State) throws -> CrampetError {
    var session = try Self.session(in: state)
    let before = session
    let error = try #require(throws: CrampetError.self) { try session.handle(input) }
    #expect(error.code == .invalidArguments)
    #expect(session == before)
    return error
  }

  @Test func startsPlanning() throws {
    let (session, events) = try AuthoringSession.start(
      projectID: "p", intent: "Open the settings", flows: [])
    #expect(session.state == .planning)
    #expect(events == [.started(intent: "Open the settings"), .stateChanged(.planning)])

    #expect(throws: CrampetError.self) {
      try AuthoringSession.start(projectID: "p", intent: " ", flows: [])
    }
    #expect(throws: CrampetError.self) {
      try AuthoringSession.start(
        projectID: "p", intent: "Open the settings", flows: [], maxSynthesisAttempts: 0)
    }
  }

  @Test(arguments: transitions)
  func takesEveryLegalTransition(_ transition: Transition) throws {
    var session = try Self.session(in: transition.from)
    let events = try session.handle(transition.input)
    #expect(session.state == transition.to)
    let stateChange: [AuthoringEvent] =
      transition.from == transition.to ? [] : [.stateChanged(transition.to)]
    #expect(events == transition.facts + stateChange)
  }

  @Test(arguments: State.allCases)
  func refusesEveryOtherInput(in state: State) throws {
    let legal = Self.transitions.filter { $0.from == state }.map(\.input)
    for input in Self.inputs where !legal.contains(input) {
      let error = try Self.expectRefused(input, in: state)
      #expect(error.message.hasSuffix("while the authoring session is \(state.rawValue)"))
    }
  }

  @Test func keepsWhatEachStateNeeds() throws {
    var session = try Self.session(in: .exploring)
    #expect(session.plan == Self.plan)

    _ = try session.handle(.asked(question: "Which account?"))
    #expect(session.question == "Which account?")
    _ = try session.handle(.answer("The test user"))
    #expect(session.question == nil)

    _ = try session.handle(.explored(Self.report))
    #expect(session.report == Self.report)
    _ = try session.handle(.rejectRecording(feedback: "Use the tab bar"))
    #expect(session.report == nil)

    _ = try session.handle(.explored(Self.report))
    _ = try session.handle(.approveRecording)
    _ = try session.handle(.synthesized(Self.draft))
    #expect(session.draft == Self.draft)
    _ = try session.handle(.verified)
    _ = try session.handle(.saved("settings.open"))
    #expect(session.savedFlow == "settings.open")
    #expect(session.error == nil)
  }

  @Test func synthesizesAgainUntilTheAttemptsRunOut() throws {
    var session = try Self.session(in: .verifying, maxSynthesisAttempts: 2)
    #expect(
      try session.handle(.verificationFailed(Self.error)) == [
        .verificationFailed(Self.error, attempt: 1), .stateChanged(.synthesizing),
      ])

    #expect(
      try session.handle(.synthesized(Self.draft)) == [
        .draftSynthesized(Self.draft, attempt: 2), .stateChanged(.verifying),
      ])
    #expect(
      try session.handle(.verificationFailed(Self.error)) == [
        .verificationFailed(Self.error, attempt: 2), .failed(Self.error), .stateChanged(.failed),
      ])
    #expect(session.error == Self.error)
  }

  @Test func refusesEmptyTexts() throws {
    let inputs: [(State, Input)] = [
      (.awaitingPlanReview, .revisePlan(feedback: "  ")),
      (.exploring, .asked(question: "")),
      (.needsInput, .answer("\n")),
      (.awaitingReview, .rejectRecording(feedback: "")),
    ]
    for (state, input) in inputs {
      try Self.expectRefused(input, in: state)
    }
  }
}
