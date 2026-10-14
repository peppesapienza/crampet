import CrampetPrimitives
import CrampetYAML

/// The parts of the flow file's vocabulary that no model type spells: keys M1 doesn't read yet, and
/// keywords the reader and the canonical writer share. The rest are each type's `CodingKeys`.
enum FlowFormat {
  /// How the reader names the file and its errors: by step id inside a step.
  static let file = YAMLFormat(
    name: "flow", errorCode: .flowInvalid,
    namedItems: .init(list: Flow.CodingKeys.steps, key: Step.CodingKeys.id, noun: "step"))

  // Keys of the v0 format that M1 doesn't read yet (D13): they get "not supported yet" rather
  // than "unknown key".
  static let laterFlowKeys = later(["platforms", "meta"])
  static let laterPreconditionKeys = later(["deepLink", "onFlowStart", "onFlowComplete"])
  /// `when`, and the actions.
  static let laterStepKeys = later([
    "when", "longPressOn", "doubleTapOn", "eraseText", "scroll", "swipe", "back", "pressKey",
    "openLink", "takeScreenshot",
  ])
  /// Per-platform selector overrides.
  static let overrides = later(
    Platform.allCases.flatMap { ["\($0.rawValue)", "\($0.rawValue)Fallbacks"] })

  private static func later(_ keys: [String]) -> LaterKeys {
    LaterKeys(keys, hint: "M1 reads the core of the flow format (D13, docs/04-flow-format.md)")
  }

  /// How `preconditions.permissions` spells a setting.
  enum PermissionGrant: String, CaseIterable {
    case allow
    case deny
    /// Not decided: the app prompts on first use.
    case reset

    init(_ state: Permission.State) {
      switch state {
      case .granted: self = .allow
      case .denied: self = .deny
      case .notDetermined: self = .reset
      }
    }

    var state: Permission.State {
      switch self {
      case .allow: .granted
      case .deny: .denied
      case .reset: .notDetermined
      }
    }
  }

  /// `handleAlert`'s `action`.
  enum AlertAction: String, CaseIterable {
    case accept, dismiss, tap

    init(_ response: Step.AlertResponse) {
      switch response {
      case .accept: self = .accept
      case .dismiss: self = .dismiss
      case .tap: self = .tap
      }
    }
  }
}
