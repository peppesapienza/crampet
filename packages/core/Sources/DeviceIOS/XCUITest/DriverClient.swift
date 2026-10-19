import CrampetDriver
import CrampetPrimitives
import Foundation

/// Typed host-side client for the driver HTTP API (docs/08-interfaces.md §1):
/// `try await client.send(.snapshot, SnapshotPayload(appId: app))`.
///
/// Errors are `CrampetError`s: a `DriverError` maps to the matching code (`TARGET_NOT_FOUND`, …),
/// transport failures to `DRIVER_UNAVAILABLE` or `TIMEOUT`, an undecodable reply to
/// `DRIVER_PROTOCOL_MISMATCH`. Cancellation throws `CancellationError`.
public struct DriverClient: Sendable {
  public let baseURL: URL
  /// HTTP timeout when a call doesn't pass its own.
  public let timeout: Duration
  private let token: String?

  /// One session for all clients (sessions live until invalidated, so none per client). Requests
  /// carry their own timeout, and the driver closes every connection after one response.
  private static let session: URLSession = {
    let configuration = URLSessionConfiguration.ephemeral
    configuration.connectionProxyDictionary = [:]  // loopback only; never go through a proxy
    configuration.waitsForConnectivity = false
    return URLSession(configuration: configuration)
  }()

  public init(baseURL: URL, token: String?, timeout: Duration = .seconds(60)) {
    self.baseURL = baseURL
    self.token = token
    self.timeout = timeout
  }

  /// A driver on `127.0.0.1:<port>`.
  public init(port: UInt16, token: String?, timeout: Duration = .seconds(60)) {
    self.init(baseURL: URL(string: "http://127.0.0.1:\(port)")!, token: token, timeout: timeout)
  }

  /// Sends one command with a fresh `commandId`. To retry a call whose outcome is unknown (a timeout
  /// or dropped connection), pass the first attempt's id: if it is still executing, the driver
  /// attaches to it instead of running it twice. The client never retries on its own.
  public func send<C: DriverCommand>(
    _ command: C,
    _ payload: C.Payload,
    commandId: UUID = UUID(),
    timeout: Duration? = nil
  ) async throws -> C.Result {
    let (data, response) = try await exchange(
      C.self, payload, commandId: commandId, timeout: timeout)
    return try Self.unwrap(C.self, C.Result.self, data, response)
  }

  public func send<C: DriverCommand>(
    _ command: C,
    commandId: UUID = UUID(),
    timeout: Duration? = nil
  ) async throws -> C.Result where C.Payload == EmptyPayload {
    try await send(command, EmptyPayload(), commandId: commandId, timeout: timeout)
  }

  /// Sends a command that answers raw bytes, e.g. `send(.screenFrame, FramePayload(scale: 0.5))`.
  public func send<C: DriverRawCommand>(
    _ command: C,
    _ payload: C.Payload,
    commandId: UUID = UUID(),
    timeout: Duration? = nil
  ) async throws -> C.Result {
    let (data, response) = try await exchange(
      C.self, payload, commandId: commandId, timeout: timeout)
    let contentType = response.value(forHTTPHeaderField: "Content-Type") ?? ""
    guard response.statusCode == 200, contentType.hasPrefix(C.Result.contentType) else {
      // A failure answers the envelope, with no data.
      _ = try Self.unwrap(C.self, EmptyPayload.self, data, response)
      throw CrampetError(
        code: .driverProtocolMismatch,
        message: "\(C.method.rawValue) \(C.path) answered \(contentType), not an error")
    }
    do throws(DriverError) {
      return try C.Result(body: data, header: response.value(forHTTPHeaderField:))
    } catch {
      throw CrampetError(error)
    }
  }

  private func exchange<C: DriverEndpoint>(
    _: C.Type, _ payload: C.Payload, commandId: UUID, timeout: Duration?
  ) async throws -> (Data, HTTPURLResponse) {
    var request = URLRequest(url: baseURL.appending(path: C.path))
    request.httpMethod = C.method.rawValue
    request.timeoutInterval = (timeout ?? self.timeout).timeInterval
    if let token {
      request.setValue("Bearer \(token)", forHTTPHeaderField: "Authorization")
    }
    if C.method == .post {
      request.setValue("application/json", forHTTPHeaderField: "Content-Type")
      request.httpBody = try JSONEncoder.driver.encode(
        DriverRequest(commandId: commandId, payload: payload))
    }

    do {
      let (data, response) = try await Self.session.data(for: request)
      guard let response = response as? HTTPURLResponse else {
        throw URLError(.badServerResponse)
      }
      return (data, response)
    } catch {
      throw Self.transportError(error, command: C.self, timeout: timeout ?? self.timeout)
    }
  }

  /// The envelope's data, or its `DriverError` as a `CrampetError`; `DRIVER_PROTOCOL_MISMATCH`
  /// when the body isn't an envelope.
  private static func unwrap<C: DriverEndpoint, R: Codable & Sendable>(
    _: C.Type, _: R.Type, _ data: Data, _ response: HTTPURLResponse
  ) throws -> R {
    let envelope: DriverResponse<R>
    do {
      envelope = try JSONDecoder.driver.decode(DriverResponse<R>.self, from: data)
    } catch {
      throw CrampetError(
        code: .driverProtocolMismatch,
        message: """
          \(C.method.rawValue) \(C.path) answered HTTP \(response.statusCode) with an unexpected \
          body: \(data.tailText(maxLength: 500))
          """
      )
    }
    do {
      return try envelope.get()
    } catch {
      throw CrampetError(error)
    }
  }

  private static func transportError<C: DriverEndpoint>(
    _ error: any Error, command: C.Type, timeout: Duration
  ) -> any Error {
    let urlError = error as? URLError
    if urlError?.code == .cancelled || Task.isCancelled { return CancellationError() }
    let what = "\(C.method.rawValue) \(C.path)"
    if urlError?.code == .timedOut {
      return CrampetError(code: .timeout, message: "The driver didn't answer \(what) in \(timeout)")
    }
    return CrampetError(
      code: .driverUnavailable,
      message: "Can't reach the driver for \(what): \(error.localizedDescription)"
    )
  }
}

extension Duration {
  /// For Foundation APIs that take seconds as a `TimeInterval`.
  fileprivate var timeInterval: TimeInterval {
    TimeInterval(components.seconds) + TimeInterval(components.attoseconds) / 1e18
  }
}

extension CrampetError {
  /// Maps a driver error to the matching Crampet code, keeping its message and hint.
  init(_ error: DriverError) {
    let code: Code =
      switch error.code {
      case .appNotRunning: .appNotRunning
      case .targetNotFound: .targetNotFound
      case .targetAmbiguous: .targetAmbiguous
      case .targetMoved: .targetMoved
      case .targetNotHittable: .targetNotHittable
      case .notFocused: .notFocused
      case .keyboardNotReady: .keyboardNotReady
      case .alertNotFound: .alertNotFound
      case .xctestException: .xctestException
      case .timeout: .timeout
      case .invalidArguments: .invalidArguments
      case .unsupported: .unsupported
      case .unauthorized: .driverUnavailable
      case .unknownCommand, .protocolMismatch: .driverProtocolMismatch
      case .internal: .internal
      }
    let message =
      error.code == .unauthorized
      ? "The driver rejected the token: \(error.message)" : error.message
    self.init(code: code, message: message, hint: error.hint)
  }
}

extension DriverClient: CustomStringConvertible, CustomDebugStringConvertible, CustomReflectable {
  /// Leaves out the token, so logs and test failures can't leak it.
  public var description: String { "DriverClient(baseURL: \(baseURL), token: <redacted>)" }
  public var debugDescription: String { description }
  public var customMirror: Mirror {
    Mirror(self, children: ["baseURL": baseURL, "timeout": timeout])
  }
}
