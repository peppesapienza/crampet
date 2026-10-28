import CrampetAuthoring
import CrampetFlows
import CrampetPrimitives
import Foundation
import Synchronization
import Testing

@testable import CrampetAgents

struct PlannerAgentTests {
  let scratch = FileManager.default.temporaryDirectory.appending(
    path: "crampet-planner-\(UUID())", directoryHint: .isDirectory)

  static let flows = [
    FlowSummary(
      id: "auth.sign-in", name: "Sign in", intent: "Sign in with the test user", tags: [],
      environments: [], path: "auth/sign-in.flow.yaml"),
    FlowSummary(
      id: "home.details-sheet", name: "Open a details sheet", intent: "Open an item's sheet",
      tags: [], environments: [], path: "home/details-sheet.flow.yaml"),
  ]

  static let request = PlanRequest(
    intent: "Sign in and open Settings", flows: flows, vars: ["TEST_USER_EMAIL"],
    secrets: ["TEST_USER_PASSWORD"])

  static let answer = """
    {"intents":["Open the Settings tab","Check the Settings screen shows"],\
    "reusedFlows":["auth.sign-in"],"vars":[],"secrets":[],\
    "openQuestions":["Which account signs in?"]}
    """

  func planner(_ backend: some AgentBackend, budget: Double? = nil) -> PlannerAgent {
    PlannerAgent(backend: backend, scratchDirectory: scratch, maxBudgetUSD: budget)
  }

  @Test func turnsTheStructuredAnswerIntoAPlan() async throws {
    let backend = FakeBackend.answering(Self.answer)
    let plan = try await planner(backend).plan(Self.request)
    #expect(
      plan
        == (try Plan(
          intents: ["Open the Settings tab", "Check the Settings screen shows"],
          reusedFlows: ["auth.sign-in"], openQuestions: [.init("Which account signs in?")])))
  }

  @Test func askesForAToollessStructuredTurnOnTheRoleModel() async throws {
    let backend = FakeBackend.answering(Self.answer)
    _ = try await planner(backend, budget: 0.5).plan(Self.request)
    let turn = try #require(backend.turns.first)
    #expect(turn.model == .sonnet)
    #expect(turn.mcpServer == nil)
    #expect(turn.maxBudgetUSD == 0.5)
    #expect(turn.outputSchema == (try AgentRole.planner.outputSchema()))
    guard case .replacing(let prompt) = turn.systemPrompt else {
      Issue.record("The system prompt should replace Claude Code's")
      return
    }
    #expect(prompt == (try AgentRole.planner.systemPrompt()))
    // Always the same directory, so Claude Code's transcripts land in one folder.
    #expect(
      turn.workingDirectory == scratch.appending(path: "planner", directoryHint: .isDirectory))
  }

  @Test func theSchemaIsJSONAndNamesEveryPart() throws {
    let schema = try #require(try AgentRole.planner.outputSchema())
    let object = try #require(
      try JSONSerialization.jsonObject(with: Data(schema.utf8)) as? [String: Any])
    let required = try #require(object["required"] as? [String])
    #expect(
      Set(required) == ["intents", "reusedFlows", "vars", "secrets", "openQuestions"])
  }

  @Test func theRequestIsInThePrompt() async throws {
    let backend = FakeBackend.answering(Self.answer)
    _ = try await planner(backend).plan(Self.request)
    let prompt = try #require(backend.turns.first?.prompt)
    #expect(prompt.contains("<intent>\nSign in and open Settings\n</intent>"))
    #expect(prompt.contains("auth.sign-in: Sign in — Sign in with the test user"))
    #expect(prompt.contains("TEST_USER_EMAIL"))
    #expect(prompt.contains("TEST_USER_PASSWORD"))
    #expect(!prompt.contains("<feedback>"))
  }

  @Test func aRevisionCarriesThePlanAndTheFeedback() async throws {
    let previous = try Plan(
      intents: ["Open Settings"], reusedFlows: ["auth.sign-in"], secrets: ["TEST_USER_PASSWORD"],
      openQuestions: [.init("Which account?", answer: "The admin")])
    let backend = FakeBackend.answering(Self.answer)
    let request = PlanRequest(
      intent: "Sign in and open Settings", flows: Self.flows,
      revision: .init(plan: previous, feedback: "Also check the version"))
    _ = try await planner(backend).plan(request)
    let prompt = try #require(backend.turns.first?.prompt)
    #expect(prompt.contains("1. Open Settings"))
    #expect(prompt.contains("Reused flows: auth.sign-in"))
    #expect(prompt.contains("Which account? — answered: The admin"))
    #expect(prompt.contains("<feedback>\nAlso check the version\n</feedback>"))
  }

  @Test func aRevisionKeepsTheAnswersAlreadyGiven() async throws {
    let previous = try Plan(
      intents: ["Open Settings"],
      openQuestions: [
        .init("Which account?", answer: "The admin"), .init("Which language?"),
      ])
    // The model leaves "Which account?" out, as asked, and asks something new.
    let backend = FakeBackend.answering(
      #"{"intents":["Open Settings"],"reusedFlows":[],"vars":[],"secrets":[],"openQuestions":["Which region?"]}"#
    )
    let request = PlanRequest(
      intent: "Open Settings", flows: Self.flows, revision: .init(plan: previous, feedback: "Go"))

    let plan = try await planner(backend).plan(request)

    #expect(
      plan.openQuestions == [.init("Which account?", answer: "The admin"), .init("Which region?")])
  }

  @Test func aQuestionAskedAgainStaysAnswered() async throws {
    let previous = try Plan(
      intents: ["Open Settings"], openQuestions: [.init("Which account?", answer: "The admin")])
    let backend = FakeBackend.answering(
      #"{"intents":["Open Settings"],"reusedFlows":[],"vars":[],"secrets":[],"openQuestions":[" Which account? "]}"#
    )
    let request = PlanRequest(
      intent: "Open Settings", flows: Self.flows, revision: .init(plan: previous, feedback: "Go"))

    let plan = try await planner(backend).plan(request)

    #expect(plan.openQuestions == [.init("Which account?", answer: "The admin")])
    #expect(plan.unansweredQuestions.isEmpty)
  }

  @Test func emptyListsReadAsNone() async throws {
    let backend = FakeBackend.answering(
      #"{"intents":["Go"],"reusedFlows":[],"vars":[],"secrets":[],"openQuestions":[]}"#)
    _ = try await planner(backend).plan(PlanRequest(intent: "Go", flows: []))
    let prompt = try #require(backend.turns.first?.prompt)
    for tag in ["flows", "vars", "secrets"] {
      #expect(prompt.contains("<\(tag)>\n(none)\n</\(tag)>"))
    }
  }

  // MARK: - Answers it refuses

  func failure(of backend: some AgentBackend) async -> CrampetError? {
    await #expect(throws: CrampetError.self) {
      try await planner(backend).plan(Self.request)
    }
  }

  func refusal(_ answer: String) async -> CrampetError? {
    await failure(of: FakeBackend.answering(answer))
  }

  @Test func refusesAPlanWithoutSteps() async {
    let error = await refusal(
      #"{"intents":[],"reusedFlows":[],"vars":[],"secrets":[],"openQuestions":[]}"#)
    #expect(error?.code == .agentOutputInvalid)
  }

  @Test func refusesABlankStep() async {
    let error = await refusal(
      #"{"intents":["  "],"reusedFlows":[],"vars":[],"secrets":[],"openQuestions":[]}"#)
    #expect(error?.code == .agentOutputInvalid)
  }

  @Test func refusesAFlowTheProjectLacks() async {
    let error = await refusal(
      #"{"intents":["Go"],"reusedFlows":["auth.login"],"vars":[],"secrets":[],"openQuestions":[]}"#
    )
    #expect(error?.code == .agentOutputInvalid)
    #expect(error?.message.contains("auth.login") == true)
  }

  @Test func refusesASecretTheProjectLacks() async {
    let error = await refusal(
      #"{"intents":["Go"],"reusedFlows":[],"vars":[],"secrets":["ADMIN_TOKEN"],"openQuestions":[]}"#
    )
    #expect(error?.code == .agentOutputInvalid)
    #expect(error?.message.contains("ADMIN_TOKEN") == true)
  }

  @Test func refusesAVariableTheProjectLacks() async {
    // Declared, but as a secret.
    let error = await refusal(
      #"{"intents":["Go"],"reusedFlows":[],"vars":["TEST_USER_PASSWORD"],"secrets":[],"openQuestions":[]}"#
    )
    #expect(error?.code == .agentOutputInvalid)
    #expect(error?.message.contains("TEST_USER_PASSWORD") == true)
  }

  @Test func acceptsTheNamesTheProjectDeclares() async throws {
    let backend = FakeBackend.answering(
      #"{"intents":["Go"],"reusedFlows":[],"vars":["TEST_USER_EMAIL"],"secrets":["TEST_USER_PASSWORD"],"openQuestions":[]}"#
    )
    let plan = try await planner(backend).plan(Self.request)
    #expect(plan.vars == ["TEST_USER_EMAIL"] && plan.secrets == ["TEST_USER_PASSWORD"])
  }

  @Test func refusesAnAnswerMissingAPart() async {
    let error = await refusal(#"{"intents":["Go"]}"#)
    #expect(error?.code == .agentOutputInvalid)
  }

  @Test func refusesAnAnswerThatIsNotJSON() async {
    let backend = FakeBackend(result: .make(structuredOutput: Data("a plan".utf8)))
    let error = await failure(of: backend)
    #expect(error?.code == .agentOutputInvalid)
  }

  @Test func refusesATurnWithoutStructuredOutput() async {
    let backend = FakeBackend(result: .make(text: "Here is a plan: …"))
    let error = await failure(of: backend)
    #expect(error?.code == .agentOutputInvalid)
  }

  // MARK: - Failures from below

  @Test func aFailedTurnIsBackendUnavailable() async {
    let backend = FakeBackend(
      result: .make(isError: true, text: "Not logged in · Please run /login"))
    let error = await failure(of: backend)
    #expect(error?.code == .agentBackendUnavailable)
    #expect(error?.message.contains("Not logged in") == true)
  }

  @Test(arguments: [ClaudeCodeResult.Subtype.errorMaxBudgetUSD, .errorMaxTurns])
  func claudeCodesCapsAreBudgetExceeded(subtype: ClaudeCodeResult.Subtype) async {
    let backend = FakeBackend(result: .make(subtype: subtype, isError: true))
    let error = await failure(of: backend)
    #expect(error?.code == .budgetExceeded)
  }

  @Test func theBackendsErrorPassesThrough() async {
    let backend = FakeBackend(error: CrampetError(code: .agentBackendUnavailable, message: "gone"))
    let error = await failure(of: backend)
    #expect(error?.message == "gone")
  }

  @Test func cancellationPassesThrough() async {
    let backend = FakeBackend(error: CancellationError())
    await #expect(throws: CancellationError.self) {
      try await planner(backend).plan(Self.request)
    }
  }

  @Test func aCancelledTurnsResultIsNotAnAnswer() async {
    // `ClaudeCodeCLI.run` returns the result a cancelled turn reports on its way out.
    let planner = planner(FakeBackend.answering(Self.answer))
    let task = Task {
      withUnsafeCurrentTask { $0?.cancel() }
      return try await planner.plan(Self.request)
    }
    await #expect(throws: CancellationError.self) { try await task.value }
  }
}

// MARK: - Through Claude Code

/// The Planner on a `ClaudeCodeCLI` over a fake `claude`: the arguments it sends and the
/// `structured_output` it reads back.
final class PlannerAgentCLITests {
  let directory = FileManager.default.temporaryDirectory.appending(
    path: "crampet-planner-cli-\(UUID())", directoryHint: .isDirectory)

  deinit {
    try? FileManager.default.removeItem(at: directory)
  }

  @Test func plansThroughClaudeCode() async throws {
    let result = """
      {"type":"result","subtype":"success","is_error":false,"duration_ms":3000,"num_turns":2,\
      "result":"{}","session_id":"abc","total_cost_usd":0.01,\
      "usage":{"input_tokens":1,"cache_creation_input_tokens":0,"cache_read_input_tokens":0,"output_tokens":1},\
      "permission_denials":[],"terminal_reason":"completed",\
      "structured_output":\(PlannerAgentTests.answer)}
      """
    let claude = FakeClaude(lines: [StreamLines.initialized, result])
    let cli = ClaudeCodeCLI(
      configuration: .init(
        executable: URL(filePath: "/usr/local/bin/claude"),
        configDirectory: directory.appending(path: "config"), authentication: .apiKey("sk-test")),
      runner: claude, environment: ["PATH": "/usr/bin"])
    let agent = PlannerAgent(backend: cli, scratchDirectory: directory.appending(path: "work"))

    let plan = try await agent.plan(PlannerAgentTests.request)

    #expect(plan.reusedFlows == ["auth.sign-in"])
    let arguments = try #require(claude.command).arguments
    #expect(arguments.starts(with: ["--bare", "-p"]))
    #expect(arguments.contains("--json-schema"))
    #expect(arguments.contains("--system-prompt"))
    #expect(arguments.contains("--tools"))
    #expect(!arguments.contains("--mcp-config"))
    #expect(!arguments.contains("--allowedTools"))
  }
}

// MARK: - Fakes

private final class FakeBackend: AgentBackend {
  private let outcome: Result<ClaudeCodeResult, any Error>
  private let recorded = Mutex<[ClaudeCodeCLI.Turn]>([])

  init(result: ClaudeCodeResult) { outcome = .success(result) }
  init(error: any Error) { outcome = .failure(error) }

  /// A backend whose turn ends with `answer` as its structured output.
  static func answering(_ answer: String) -> FakeBackend {
    FakeBackend(result: .make(structuredOutput: Data(answer.utf8)))
  }

  var turns: [ClaudeCodeCLI.Turn] { recorded.withLock { $0 } }

  func run(
    _ turn: ClaudeCodeCLI.Turn,
    onEvent: @escaping @Sendable (ClaudeCodeEvent) async -> Void
  ) async throws -> ClaudeCodeResult {
    recorded.withLock { $0.append(turn) }
    return try outcome.get()
  }
}

extension ClaudeCodeResult {
  fileprivate static func make(
    subtype: Subtype = .success, isError: Bool = false, text: String? = nil,
    structuredOutput: Data? = nil
  ) -> ClaudeCodeResult {
    ClaudeCodeResult(
      sessionID: "abc", subtype: subtype, isError: isError, text: text,
      structuredOutput: structuredOutput, costUSD: 0.01, turns: 2, duration: .seconds(3),
      usage: .init(
        inputTokens: 1, outputTokens: 1, cacheCreationInputTokens: 0, cacheReadInputTokens: 0),
      terminalReason: .completed, permissionDenials: 0)
  }
}
