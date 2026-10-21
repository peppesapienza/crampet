import CrampetPrimitives

/// How to launch the app under test: before a flow (`preconditions.launchApp`) or mid-flow
/// (`launchApp` step).
public struct AppLaunch: Hashable, Sendable {
  /// Uninstall and reinstall first, so the app starts with no data.
  public let clearState: Bool
  /// Launch arguments, e.g. `-crampetTestMode`.
  public let arguments: [Template]
  public let environment: [String: Template]

  /// - Throws: `FLOW_INVALID` for a secret in `arguments`, which process listings and logs show.
  public init(
    clearState: Bool = false, arguments: [Template] = [], environment: [String: Template] = [:]
  ) throws {
    self.clearState = clearState
    self.arguments = arguments
    self.environment = environment
    if arguments.contains(where: \.containsSecret) {
      throw CrampetError.flowInvalid(
        "Launch arguments can't use ${secrets.…}", hint: "Pass secrets in `environment` instead")
    }
  }
}
