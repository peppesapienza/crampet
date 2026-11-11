import CrampetAuthoring
import CrampetPrimitives
import Foundation
import Synchronization

/// The Operator on an agent backend: walks an approved plan on the device through Crampet's MCP
/// tools, one `claude` invocation per turn, resuming one conversation (docs/06-agents.md §1).
///
/// One per authoring session: it holds the session's tools, values and conversation. The tools
/// record the trace and how a turn ended (`finish`, `ask_user`); the host reads that back through
/// `Host.outcome`, since Agents never imports AgentTools (boundary 3).
public final class OperatorAgent: Explorer {
  /// What only the host (Engine) can see or must record.
  public struct Host: Sendable {
    /// How the turn that just returned ended, as the session's tools recorded it: `finish` or
    /// `ask_user`, `nil` when the agent called neither. The host starts each turn's tools clean
    /// (`DeviceTools.beginTurn`), so an earlier turn's end is never this one's.
    public let outcome: @Sendable (SessionID) async throws -> ExplorationOutcome?
    /// What each invocation spent, failed and cancelled ones included, for the session's
    /// `ToolBudget`: each resumed invocation reports only its own.
    public let spent: @Sendable (SessionID, Spend) async -> Void
    /// Every event of every invocation, for the UI's narration and the event log; `system/init`
    /// (`.started`) names the model the alias resolved to (D12).
    public let event: @Sendable (SessionID, ClaudeCodeEvent) async -> Void

    public init(
      outcome: @escaping @Sendable (SessionID) async throws -> ExplorationOutcome?,
      spent: @escaping @Sendable (SessionID, Spend) async -> Void = { _, _ in },
      event: @escaping @Sendable (SessionID, ClaudeCodeEvent) async -> Void = { _, _ in }
    ) {
      self.outcome = outcome
      self.spent = spent
      self.event = event
    }
  }

  public struct Spend: Hashable, Sendable {
    public let turns: Int
    public let usd: Double
  }

  let backend: any AgentBackend
  let model: ClaudeModel
  let tools: ClaudeCodeCLI.Turn.MCPServer
  let scratchDirectory: URL
  let maxBudgetUSD: Double?
  let maxTurns: Int?
  let variables: [String: String]
  let host: Host
  private let sessions = Mutex<[SessionID: SessionState]>([:])

  /// - Parameters:
  ///   - tools: The session's MCP tool endpoint.
  ///   - scratchDirectory: Holds the role's working directory, always the same one so Claude
  ///     Code's transcripts of the session land in one folder.
  ///   - maxBudgetUSD, maxTurns: Claude Code's own caps for the whole session (D38), a backstop
  ///     to `ToolBudget`: set them past its limits so the agent has room to call `finish`. Each
  ///     invocation gets what's left.
  ///   - variables: The values of the plan's `${vars}`, which the agent types as given. Secrets
  ///     are never passed: the prompt names them for `fill_secret` (boundary 7).
  public init(
    backend: some AgentBackend, model: ClaudeModel = AgentRole.operator.defaultModel,
    tools: ClaudeCodeCLI.Turn.MCPServer, scratchDirectory: URL, maxBudgetUSD: Double? = nil,
    maxTurns: Int? = nil, variables: [String: String] = [:], host: Host
  ) {
    self.backend = backend
    self.model = model
    self.tools = tools
    self.scratchDirectory = scratchDirectory
    self.maxBudgetUSD = maxBudgetUSD
    self.maxTurns = maxTurns
    self.variables = variables
    self.host = host
  }

  /// Runs one turn: `.start` begins a new conversation, `.answer` and `.feedback` resume it.
  ///
  /// A turn the agent ends without `finish` or `ask_user` comes back as `.asked` with its last
  /// words: the human decides how it goes on, and the conversation can still resume.
  ///
  /// - Throws: `INVALID_ARGS` for a resume before `.start` or a plan variable with no value,
  ///   `BUDGET_EXCEEDED` when Claude Code's caps stop the turn or the session's are spent,
  ///   `AGENT_BACKEND_UNAVAILABLE` when the turn fails or Crampet's tools didn't connect, and
  ///   `CancellationError` when cancelled.
  public func explore(_ turn: ExplorationTurn, in session: SessionID) async throws
    -> ExplorationOutcome
  {
    let prompt = try prompt(for: turn)
    let (conversation, spent) = try state(for: turn, in: session)
    let claudeTurn = ClaudeCodeCLI.Turn(
      prompt: prompt,
      conversation: conversation,
      model: model,
      systemPrompt: .replacing(try AgentRole.operator.systemPrompt()),
      mcpServer: tools,
      maxBudgetUSD: try maxBudgetUSD.map { try left($0 - spent.usd) },
      maxTurns: try maxTurns.map { try left($0 - spent.turns) },
      workingDirectory: scratchDirectory.appending(
        path: AgentRole.operator.rawValue, directoryHint: .isDirectory)
    )

    let startup = Startup()
    let host = host
    let result: ClaudeCodeResult
    do {
      result = try await backend.run(claudeTurn) { event in
        switch event {
        case .started(let info): startup.session.withLock { $0 = info }
        case .finished(let result): startup.result.withLock { $0 = result }
        default: break
        }
        await host.event(session, event)
      }
    } catch {
      // A turn that failed after reporting its result still spent it; one that died before has
      // nothing to count.
      if let reported = startup.result.withLock({ $0 }) {
        await account(reported, in: conversation, of: session)
      }
      throw error
    }
    await account(result, in: conversation, of: session)
    // A cancelled turn still reports a result, which isn't how it ended.
    try Task.checkCancellation()

    // The tools' record wins: an agent that called `finish` and then hit a cap still finished.
    if let outcome = try await host.outcome(session) { return outcome }
    try result.checkCompleted(by: "The Operator")
    if let started = startup.session.withLock({ $0 }), !started.isConnected(tools.name) {
      throw CrampetError(
        code: .agentBackendUnavailable,
        message: """
          The Operator couldn't reach Crampet's device tools \
          (\(started.mcpServers[tools.name]?.rawValue ?? "not listed"))
          """,
        hint: "Run `crampet doctor`")
    }
    let said = result.text?.trimmingCharacters(in: .whitespacesAndNewlines) ?? ""
    return .asked(
      question: said.isEmpty
        ? "The Operator stopped without finishing or asking anything. How should it go on?"
        : said)
  }

  /// Adds what an invocation spent to the session's, for Claude Code's caps and the host's budget.
  private func account(
    _ result: ClaudeCodeResult, in conversation: ClaudeCodeCLI.Turn.Conversation,
    of session: SessionID
  ) async {
    let spend = Spend(turns: result.turns, usd: result.costUSD)
    sessions.withLock { sessions in
      // Only once `claude` reported a result is there a conversation to resume.
      if case .new(let id) = conversation { sessions[session, default: .init()].conversation = id }
      sessions[session, default: .init()].add(spend)
    }
    await host.spent(session, spend)
  }

  /// The conversation the turn runs in and what the session spent before it.
  private func state(for turn: ExplorationTurn, in session: SessionID) throws
    -> (ClaudeCodeCLI.Turn.Conversation, Spend)
  {
    let state = sessions.withLock { $0[session] } ?? .init()
    let spent = Spend(turns: state.turns, usd: state.usd)
    switch turn {
    case .start:
      // A new id on every start, so starting again after a failed first turn never collides with
      // a conversation Claude Code already saved.
      return (.new(UUID()), spent)
    case .answer, .feedback:
      guard let id = state.conversation else {
        throw CrampetError(
          code: .invalidArguments,
          message: "The Operator has no conversation to resume in session \(session)",
          hint: "Start the exploration first")
      }
      return (.resume(id.uuidString.lowercased()), spent)
    }
  }

  /// What's left of a cap, refused once it's spent: Claude Code would stop at once anyway.
  private func left<Amount: Numeric & Comparable>(_ amount: Amount) throws -> Amount {
    guard amount > .zero else {
      throw CrampetError(
        code: .budgetExceeded, message: "The Operator's budget for this session is spent")
    }
    return amount
  }
}

// MARK: - Session state

extension OperatorAgent {
  /// A session's conversation with the agent, once one exists, and what all its invocations
  /// spent: Claude Code's caps are the session's, not one invocation's.
  struct SessionState {
    var conversation: UUID?
    var turns = 0
    var usd = 0.0

    mutating func add(_ spend: Spend) {
      turns += spend.turns
      usd += spend.usd
    }
  }

  /// `system/init` and the result, as the turn's event handler saw them.
  fileprivate final class Startup: Sendable {
    let session = Mutex<ClaudeCodeEvent.Session?>(nil)
    let result = Mutex<ClaudeCodeResult?>(nil)
  }
}

// MARK: - The prompt

extension OperatorAgent {
  /// The turn's message. The first carries the approved plan; the person's and the project's text
  /// sits in tags, as data. Answers and feedback are short: the conversation has the rest.
  func prompt(for turn: ExplorationTurn) throws -> String {
    switch turn {
    case .start(let plan):
      let values = try plan.vars.map { name in
        guard let value = variables[name] else {
          throw CrampetError(
            code: .invalidArguments, message: "The plan's variable `\(name)` has no value")
        }
        return "\(name) = \(value)"
      }
      let answers = plan.openQuestions.compactMap { question in
        question.answer.map { "\(question.text) — \($0)" }
      }
      return [
        plan.intents.enumerated().map { "\($0.offset + 1). \($0.element)" }.section("steps"),
        plan.reusedFlows.map(\.rawValue).section("reused_flows"),
        answers.section("answers"),
        values.section("vars"),
        plan.secrets.section("secrets"),
        """
        The reused flows already ran, so the app is on the screen they end on. Walk the steps in \
        order from the current screen, calling `mark_step` after each one. Type a variable's \
        value exactly as given; type a secret only with `fill_secret` and its name.
        """,
      ].joined(separator: "\n")
    case .answer(let answer):
      return [
        [answer].section("answer"),
        "That is the person's answer to your question. Go on with the plan from the current screen.",
      ].joined(separator: "\n")
    case .feedback(let feedback):
      return [
        [feedback].section("feedback"),
        """
        The person rejected the recording for this reason, so it starts over: the app was \
        launched again and the reused flows ran, so it's on the screen they end on. Walk the \
        steps again from there, calling `mark_step` after each one and doing what the feedback \
        asks, then call `finish` again.
        """,
      ].joined(separator: "\n")
    }
  }
}
