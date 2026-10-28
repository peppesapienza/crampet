import CrampetAuthoring
import CrampetPrimitives
import Testing

/// A plan's invariants, and its review: edits replace it whole (D52), and approval waits for
/// answers.
struct PlanTests {
  @Test func allowsARepeatedIntent() throws {
    let plan = try Plan(intents: ["Tap Next", "Tap Next"])
    #expect(plan.intents.count == 2)
  }

  @Test(
    arguments: [
      { try Plan(intents: []) },
      { try Plan(intents: ["Open Settings", " "]) },
      { try Plan(intents: ["Open Settings"], vars: [""]) },
      { try Plan(intents: ["Open Settings"], secrets: ["\t"]) },
      { try Plan(intents: ["Open Settings"], openQuestions: [Plan.Question(" ")]) },
      { try Plan(intents: ["Open Settings"], openQuestions: [Plan.Question("Who?", answer: "")]) },
      { try Plan(intents: ["Open Settings"], reusedFlows: ["auth.login", "auth.login"]) },
      { try Plan(intents: ["Open Settings"], vars: ["HOST", "HOST"]) },
      { try Plan(intents: ["Open Settings"], secrets: ["PASSWORD", "PASSWORD"]) },
      {
        try Plan(
          intents: ["Open Settings"], openQuestions: [Plan.Question("Who?"), Plan.Question("Who?")])
      },
    ] as [@Sendable () throws -> Plan])
  func refusesAnInvalidPlan(_ make: @Sendable () throws -> Plan) {
    let error = #expect(throws: CrampetError.self) { try make() }
    #expect(error?.code == .invalidArguments)
  }

  @Test func refusesToApproveWhileAQuestionIsOpen() throws {
    let asking = try Plan(
      intents: ["Sign in", "Open Settings"],
      openQuestions: [Plan.Question("Which test user?"), Plan.Question("Light or dark?")])
    var session = try AuthoringSessionTests.session(in: .planning)
    _ = try session.handle(.planned(asking))

    let error = try #require(throws: CrampetError.self) { try session.handle(.approvePlan) }
    #expect(error.message == "The plan asks “Which test user?”")
    #expect(session.state == .awaitingPlanReview)

    let answered = try Plan(
      intents: asking.intents,
      openQuestions: [
        Plan.Question("Which test user?", answer: "qa@example.com"),
        Plan.Question("Light or dark?", answer: "Either"),
      ])
    #expect(try session.handle(.editPlan(answered)) == [.planEdited(answered)])
    #expect(session.plan?.unansweredQuestions == [])
    #expect(
      try session.handle(.approvePlan) == [.planApproved(answered), .stateChanged(.preparing)])
  }

  @Test func refusesAFlowTheProjectLacks() throws {
    let unknown = try Plan(intents: ["Open Settings"], reusedFlows: ["auth.sso"])

    let error = try AuthoringSessionTests.expectRefused(.planned(unknown), in: .planning)
    #expect(error.message == "The plan reuses `auth.sso`, which the project lacks")
    try AuthoringSessionTests.expectRefused(.editPlan(unknown), in: .awaitingPlanReview)
  }

  @Test func usesOnlyWhatTheRequestHas() throws {
    let request = PlanRequest(
      intent: "Sign in", flows: [], vars: ["EMAIL"], secrets: ["PASSWORD"])

    try Plan(intents: ["Go"], vars: ["EMAIL"], secrets: ["PASSWORD"]).check(against: request)
    let variable = #expect(throws: CrampetError.self) {
      try Plan(intents: ["Go"], vars: ["PASSWORD"]).check(against: request)
    }
    #expect(variable?.message == "The plan uses the variable `PASSWORD`, which the project lacks")
    let secret = #expect(throws: CrampetError.self) {
      try Plan(intents: ["Go"], secrets: ["EMAIL"]).check(against: request)
    }
    #expect(secret?.message == "The plan uses the secret `EMAIL`, which the project lacks")
    let flow = #expect(throws: CrampetError.self) {
      try Plan(intents: ["Go"], reusedFlows: ["auth.sso"]).check(against: request)
    }
    #expect(flow?.message == "The plan reuses `auth.sso`, which the project lacks")
  }

  @Test func keepsThePlanWhileRevisingIt() throws {
    var session = try AuthoringSessionTests.session(in: .awaitingPlanReview)
    _ = try session.handle(.revisePlan(feedback: "Skip the login"))
    // Engine sends it back to the Planner with the feedback (`PlanRequest.Revision`).
    #expect(session.plan == AuthoringSessionTests.plan)

    let revised = try Plan(intents: ["Open Settings"])
    _ = try session.handle(.planned(revised))
    #expect(session.plan == revised)
  }
}
