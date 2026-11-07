import CrampetPrimitives
import CrampetProjects
import Foundation
import Synchronization

/// What one tool session may spend (`agents.<role>.budget`, D38), enforced in the tool layer
/// (docs/06-agents.md §3): once a limit is reached, every tool but those that end the turn refuses
/// with `BUDGET_EXCEEDED`, so the agent wraps up. Time runs from the session's start; turns and
/// dollars are the agent's, which only its stream knows, so the host reports them with `add`.
public final class ToolBudget: Sendable {
  public enum Limit: String, Sendable, Hashable {
    case turns, dollars, time
  }

  public let budget: ProjectConfig.Budget
  private let start: ContinuousClock.Instant
  private let spent = Mutex<(turns: Int, usd: Double)>((0, 0))

  /// - Parameter start: When the session began; now unless it began before its tools were served.
  public init(_ budget: ProjectConfig.Budget, start: ContinuousClock.Instant = .now) {
    self.budget = budget
    self.start = start
  }

  /// Adds what one `claude` invocation spent, from its result (`num_turns`, `total_cost_usd`):
  /// each turn of a resumed conversation (`claude --resume`) reports only its own.
  public func add(turns: Int, usd: Double) {
    spent.withLock { $0 = ($0.turns + turns, $0.usd + usd) }
  }

  /// The first limit reached, if any: the host stops the agent once it's had a grace period to
  /// call `finish`.
  public var exceeded: Limit? {
    let (turns, usd) = spent.withLock { $0 }
    if turns >= budget.maxTurns { return .turns }
    if usd >= budget.maxUSD { return .dollars }
    if ContinuousClock.now - start >= budget.maxTime { return .time }
    return nil
  }

  /// What a tool that doesn't end the turn gets instead of running, or `nil` while it may run.
  var refusal: CrampetError? {
    guard let limit = exceeded else { return nil }
    return CrampetError(
      code: .budgetExceeded, message: "This session's budget of \(describe(limit)) is spent",
      hint: "Call `finish` saying what you did and what's left, then end your turn")
  }

  private func describe(_ limit: Limit) -> String {
    switch limit {
    case .turns: "\(budget.maxTurns) turns"
    case .dollars: String(format: "$%.2f", budget.maxUSD)
    case .time:
      budget.maxTime.formatted(.units(allowed: [.hours, .minutes, .seconds], width: .wide))
    }
  }
}
