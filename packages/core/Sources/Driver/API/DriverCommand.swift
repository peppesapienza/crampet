import Foundation

public enum HTTPMethod: String, Codable, Sendable {
  case get = "GET"
  case post = "POST"
}

/// One method + path of the driver API, whatever its answer's shape.
public protocol DriverEndpoint<Payload>: Sendable {
  associatedtype Payload: Codable & Sendable = EmptyPayload

  static var method: HTTPMethod { get }
  static var path: String { get }
}

/// A command whose answer is the JSON envelope, `DriverResponse<Result>`.
public protocol DriverCommand<Payload, Result>: DriverEndpoint {
  associatedtype Result: Codable & Sendable = EmptyPayload
}

/// A command whose answer is raw bytes (a frame's JPEG), not JSON and base64, with its metadata in
/// headers. A failure still answers the JSON envelope, with no `data`.
public protocol DriverRawCommand<Payload, Result>: DriverEndpoint {
  associatedtype Result: DriverRawBody
}

/// The answer of a `DriverRawCommand`.
public protocol DriverRawBody: Sendable {
  static var contentType: String { get }
  var body: Data { get }
  /// Metadata headers; `Content-Type` is `contentType`.
  var headers: [String: String] { get }
  /// Reads an answer back. `header` looks a header up by name, ignoring case (as
  /// `HTTPURLResponse.value(forHTTPHeaderField:)` does); a missing or malformed one is
  /// `PROTOCOL_MISMATCH`.
  init(body: Data, header: (String) -> String?) throws(DriverError)
}

/// Re-sending a `commandId` that is still executing attaches to it instead of running it twice.
public struct DriverRequest<Payload: Codable & Sendable>: Codable, Sendable {
  public let commandId: UUID
  public let payload: Payload

  public init(commandId: UUID = UUID(), payload: Payload) {
    self.commandId = commandId
    self.payload = payload
  }
}

extension DriverRequest: Equatable where Payload: Equatable {}

public struct DriverResponse<Result: Codable & Sendable>: Codable, Sendable {
  public let ok: Bool
  public let data: Result?
  public let error: DriverError?

  public static func success(_ data: Result) -> Self {
    Self(ok: true, data: data, error: nil)
  }

  public static func failure(_ error: DriverError) -> Self {
    Self(ok: false, data: nil, error: error)
  }

  private init(ok: Bool, data: Result?, error: DriverError?) {
    self.ok = ok
    self.data = data
    self.error = error
  }

  public func get() throws(DriverError) -> Result {
    if ok, let data { return data }
    throw error
      ?? DriverError(code: .protocolMismatch, message: "Response has neither data nor error")
  }
}

public struct EmptyPayload: Codable, Sendable, Hashable {
  public init() {}
}

public struct DriverError: Error, Codable, Sendable, Hashable {
  public enum Code: String, Codable, Sendable, CaseIterable {
    case appNotRunning = "APP_NOT_RUNNING"
    case targetNotFound = "TARGET_NOT_FOUND"
    case targetAmbiguous = "TARGET_AMBIGUOUS"
    case targetMoved = "TARGET_MOVED"
    case targetNotHittable = "TARGET_NOT_HITTABLE"
    case notFocused = "NOT_FOCUSED"
    case keyboardNotReady = "KEYBOARD_NOT_READY"
    case alertNotFound = "ALERT_NOT_FOUND"
    case xctestException = "XCTEST_EXCEPTION"
    case timeout = "TIMEOUT"
    case invalidArguments = "INVALID_ARGS"
    case unsupported = "UNSUPPORTED"
    case unauthorized = "UNAUTHORIZED"
    case unknownCommand = "UNKNOWN_COMMAND"
    case protocolMismatch = "PROTOCOL_MISMATCH"
    case `internal` = "INTERNAL"
  }

  public let code: Code
  public let message: String
  public let hint: String?

  public init(code: Code, message: String, hint: String? = nil) {
    self.code = code
    self.message = message
    self.hint = hint
  }
}
