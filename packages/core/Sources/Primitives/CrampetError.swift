public struct CrampetError: Error, Codable, Sendable, Hashable {
  public enum Code: String, Codable, Sendable, CaseIterable {
    case projectUnsupported = "PROJECT_UNSUPPORTED"
    case buildFailed = "BUILD_FAILED"
    case deviceUnavailable = "DEVICE_UNAVAILABLE"
    case driverUnavailable = "DRIVER_UNAVAILABLE"
    case driverStartFailed = "DRIVER_START_FAILED"
    case driverProtocolMismatch = "DRIVER_PROTOCOL_MISMATCH"
    case deviceNotFound = "DEVICE_NOT_FOUND"
    case toolchainMissing = "TOOLCHAIN_MISSING"
    case processFailed = "PROCESS_FAILED"
    case flowInvalid = "FLOW_INVALID"
    /// A project file can't be read: `crampet.yaml` (an unknown key, a value of the wrong kind,
    /// D17) or an environment's `.crampet/env/<name>.env` (a line that isn't `NAME=value`, or a
    /// name the environment doesn't declare).
    case configInvalid = "CONFIG_INVALID"
    case selectorNotFound = "SELECTOR_NOT_FOUND"
    case ambiguousSelector = "AMBIGUOUS_SELECTOR"
    case targetNotFound = "TARGET_NOT_FOUND"
    /// An assertion step found the element, but not as the flow expects (text, still showing).
    case assertionFailed = "ASSERTION_FAILED"
    case targetAmbiguous = "TARGET_AMBIGUOUS"
    case targetMoved = "TARGET_MOVED"
    case targetNotHittable = "TARGET_NOT_HITTABLE"
    case appNotRunning = "APP_NOT_RUNNING"
    case notFocused = "NOT_FOCUSED"
    case keyboardNotReady = "KEYBOARD_NOT_READY"
    case alertNotFound = "ALERT_NOT_FOUND"
    case xctestException = "XCTEST_EXCEPTION"
    case budgetExceeded = "BUDGET_EXCEEDED"
    /// An agent's action on a `dangerousLabels` element, refused until the user confirms it.
    case confirmationRequired = "CONFIRMATION_REQUIRED"
    case agentBackendUnavailable = "AGENT_BACKEND_UNAVAILABLE"
    /// An agent answered, but not with what its role needs (a plan that breaks the plan's rules).
    case agentOutputInvalid = "AGENT_OUTPUT_INVALID"
    case secretNotFound = "SECRET_NOT_FOUND"
    /// Crampet's own store (`crampet.sqlite`) couldn't be read or written.
    case storageFailed = "STORAGE_FAILED"
    case timeout = "TIMEOUT"
    case invalidArguments = "INVALID_ARGS"
    case unsupported = "UNSUPPORTED"
    case `internal` = "INTERNAL"
  }

  public var code: Code
  public var message: String
  public var hint: String?

  public init(code: Code, message: String, hint: String? = nil) {
    self.code = code
    self.message = message
    self.hint = hint
  }

  /// `error` itself when it's a `CrampetError`, else one with `code` and its description. Check
  /// for cancellation before wrapping: a `CancellationError` should pass through.
  public init(wrapping error: any Error, code: Code = .internal) {
    self = error as? CrampetError ?? CrampetError(code: code, message: "\(error)")
  }
}

extension CrampetError: CustomStringConvertible {
  public var description: String {
    line + (hint.map { " (hint: \($0))" } ?? "")
  }

  /// `TARGET_NOT_FOUND: Nothing on screen matches …`, without the hint.
  public var line: String { "\(code.rawValue): \(message)" }

  /// `line`, then `hint: …` as a line of its own: for a report with room for the hint.
  public var lines: [String] {
    [line] + (hint.map { ["hint: \($0)"] } ?? [])
  }
}
