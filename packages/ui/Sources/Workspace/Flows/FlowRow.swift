import CrampetExecution
import CrampetFlows
import CrampetPrimitives

/// One flow in the Flows table: what its columns show.
public struct FlowRow: Identifiable, Hashable, Sendable {
  public let flow: Flow
  /// Its latest recorded result; `nil` when it never ran.
  public let lastResult: RecordedResult?
  /// Its steps as the structured view shows them, made once as the table reloads.
  public let steps: [StepRow]

  public init(flow: Flow, lastResult: RecordedResult? = nil) {
    self.flow = flow
    self.lastResult = lastResult
    steps = flow.steps.map(StepRow.init)
  }

  public var id: FlowID { flow.id }
  public var stepCount: Int { steps.count }
  public var worstGrade: ElementSelector.Grade? { flow.weakestSelectorGrade }

  /// Whether the flow, its id or its tags match what the search field holds.
  func matches(_ search: String) -> Bool {
    let words = search.split(whereSeparator: \.isWhitespace)
    let haystack = ([flow.id.rawValue, flow.name, flow.intent] + flow.tags).joined(separator: "\n")
    return words.allSatisfy { haystack.localizedStandardContains($0) }
  }
}
