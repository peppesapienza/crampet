import CrampetFlows

/// One step as the structured view shows it: its intent, action, selector and grade.
public struct StepRow: Identifiable, Hashable, Sendable {
  public let id: Step.ID
  public let intent: String
  /// The action's key in a flow file, e.g. `tapOn`.
  public let action: String
  /// What the action carries besides a selector: typed text, an expected value, a called flow.
  public let detail: String?
  /// As a flow file writes it.
  public let selector: String?
  public let fallbacks: [String]
  public let grade: ElementSelector.Grade?
  public let isLocked: Bool
  public let isOptional: Bool
  public let note: String?

  public init(_ step: Step) {
    id = step.id
    intent = step.intent
    action = step.action.kind.rawValue
    detail = step.action.detail
    selector = step.action.selector?.description
    fallbacks = step.action.target?.fallbacks.map(\.description) ?? []
    grade = step.grade
    isLocked = step.isLocked
    isOptional = step.isOptional
    note = step.note
  }
}

extension Step.Action {
  fileprivate var detail: String? {
    switch self {
    case .launchApp(let launch): launch.summary
    case .inputText(let input):
      "\"\(input.text)\"" + (input.mode == .default ? "" : " (\(input.mode.rawValue))")
    case .scrollUntilVisible(let scroll):
      "\(scroll.direction.rawValue), at most \(scroll.maxScrolls) times"
    case .waitFor(let wait): wait.state.rawValue
    case .assertText(let assertion): assertion.expected.description
    case .handleAlert(let response):
      switch response {
      case .accept: "accept"
      case .dismiss: "dismiss"
      case .tap(let button): "tap \"\(button)\""
      }
    case .runFlow(let call):
      ([call.ref.rawValue] + call.vars.sorted { $0.key < $1.key }.map { "\($0.key)=\($0.value)" })
        .joined(separator: " ")
    case .tapOn, .hideKeyboard, .assertVisible, .assertNotVisible: nil
    }
  }
}

extension AppLaunch {
  fileprivate var summary: String? {
    let parts = [
      clearState ? "clear state" : nil,
      arguments.isEmpty ? nil : arguments.map(\.description).joined(separator: " "),
    ].compactMap(\.self)
    return parts.isEmpty ? nil : parts.joined(separator: ", ")
  }
}
