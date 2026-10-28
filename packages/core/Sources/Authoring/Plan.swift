import CrampetPrimitives

/// What the Planner proposes and the human edits and approves before exploration
/// (docs/06-agents.md §1). An edit replaces the whole plan (D52).
///
/// Invariants, checked by `init`: at least one intent; no blank intent, name, question or answer;
/// no reused flow, variable, secret or question twice (an intent can repeat: "Tap Next" twice).
public struct Plan: Hashable, Sendable {
  /// Something the Planner couldn't decide alone ("Which test user signs in?"). The human answers
  /// it in plan review, and the Operator gets the answer with the plan.
  public struct Question: Hashable, Sendable {
    public let text: String
    public let answer: String?

    public init(_ text: String, answer: String? = nil) {
      self.text = text
      self.answer = answer
    }
  }

  /// The journey's steps, in order, after the reused flows.
  public let intents: [String]
  /// Flows that run deterministically, in order, before the Operator starts (e.g. `auth.login`).
  public let reusedFlows: [FlowID]
  /// Names of the `${vars.…}` and `${secrets.…}` the journey needs, never values.
  public let vars: [String]
  public let secrets: [String]
  public let openQuestions: [Question]

  public init(
    intents: [String], reusedFlows: [FlowID] = [], vars: [String] = [], secrets: [String] = [],
    openQuestions: [Question] = []
  ) throws {
    self.intents = intents
    self.reusedFlows = reusedFlows
    self.vars = vars
    self.secrets = secrets
    self.openQuestions = openQuestions

    guard !intents.isEmpty else {
      throw CrampetError.invalid("A plan needs at least one intent")
    }
    let questions = openQuestions.map(\.text)
    let texts = [
      ("intent", intents), ("var", vars), ("secret", secrets), ("question", questions),
      ("answer", openQuestions.compactMap(\.answer)),
    ]
    for (kind, list) in texts {
      if list.contains(where: \.isBlank) {
        throw CrampetError.invalid("A plan has an empty \(kind)")
      }
    }
    let unique = [
      ("reused flow", reusedFlows.map(\.rawValue)), ("var", vars), ("secret", secrets),
      ("question", questions),
    ]
    for (kind, list) in unique {
      if let duplicate = list.firstDuplicate {
        throw CrampetError.invalid("The \(kind) `\(duplicate)` is in the plan twice")
      }
    }
  }

  public var unansweredQuestions: [Question] {
    openQuestions.filter { $0.answer == nil }
  }

  /// Approval waits for every open question's answer.
  func checkApprovable() throws {
    if let question = openQuestions.first(where: { $0.answer == nil }) {
      throw CrampetError.invalid(
        "The plan asks “\(question.text)”", hint: "Answer its open questions, then approve it.")
    }
  }

  /// A plan may use only what the project has: its flows and the variable and secret names its
  /// environments declare.
  public func check(against request: PlanRequest) throws {
    try checkReused(in: Set(request.flows.map(\.id)))
    if let name = vars.first(where: { !request.vars.contains($0) }) {
      throw CrampetError.invalid("The plan uses the variable `\(name)`, which the project lacks")
    }
    if let name = secrets.first(where: { !request.secrets.contains($0) }) {
      throw CrampetError.invalid("The plan uses the secret `\(name)`, which the project lacks")
    }
  }

  /// A plan may reuse only the project's flows.
  func checkReused(in flows: Set<FlowID>) throws {
    if let unknown = reusedFlows.first(where: { !flows.contains($0) }) {
      throw CrampetError.invalid("The plan reuses `\(unknown)`, which the project lacks")
    }
  }
}

extension CrampetError {
  /// `INVALID_ARGS`: what Authoring refuses, from an agent or the human.
  static func invalid(_ message: String, hint: String? = nil) -> CrampetError {
    CrampetError(code: .invalidArguments, message: message, hint: hint)
  }
}

extension String {
  var isBlank: Bool { allSatisfy(\.isWhitespace) }
}

extension Array where Element: Hashable {
  fileprivate var firstDuplicate: Element? {
    var seen = Set<Element>()
    return first { !seen.insert($0).inserted }
  }
}
