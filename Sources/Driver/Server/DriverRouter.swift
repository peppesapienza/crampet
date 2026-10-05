import CrampetHTTP
import Foundation

/// Maps HTTP requests to typed command handlers: auth, routing, `commandId` dedup, and the JSON
/// envelope. Command outcomes (including `DriverError`s) are HTTP 200; only transport problems
/// (auth, unregistered command, malformed body) use 4xx.
///
/// `@MainActor` on purpose, an exception to "library code is never MainActor": handlers drive
/// XCTest, which is main-thread only.
@MainActor
public final class DriverRouter {
  private typealias Handler = @MainActor (HTTPRequest) async -> Result<Data, DriverError>

  private let token: String?
  private var handlers: [Route: Handler] = [:]
  private var inFlight: [UUID: Task<Result<Data, DriverError>, Never>] = [:]

  /// Paths of the registered commands, sorted; what `health` reports as `supportedCommands`.
  public var supportedCommands: [String] {
    handlers.keys.map(\.path).sorted()
  }

  /// A router with no commands: every request is 404 `UNKNOWN_COMMAND` until `handle` registers
  /// its command.
  public init(token: String?) {
    self.token = token
  }

  /// Registers (or replaces) the handler for `command`.
  public func handle<C: DriverCommand>(
    _ command: C,
    _ body: @escaping @MainActor (C.Payload) async throws(DriverError) -> C.Result
  ) {
    handlers[Route(C.self)] = { request in await Self.run(body, with: request) }
  }

  private static func run<P: Codable & Sendable, R: Codable & Sendable>(
    _ body: @MainActor (P) async throws(DriverError) -> R,
    with request: HTTPRequest
  ) async -> Result<Data, DriverError> {
    do throws(DriverError) {
      let payload = try request.payload(as: P.self)
      return .success(DriverResponse.success(try await body(payload)).encoded)
    } catch {
      return .failure(error)
    }
  }

  public func respond(to request: HTTPRequest) async -> HTTPResponse {
    do throws(DriverError) {
      try authorize(request)
      let handler = try handler(for: request)
      let body = try await deduplicating(request.commandId) { await handler(request) }.get()
      return .json(status: 200, body)
    } catch {
      return .json(
        status: error.code.httpStatus, DriverResponse<EmptyPayload>.failure(error).encoded)
    }
  }

  private func authorize(_ request: HTTPRequest) throws(DriverError) {
    if let token, request.headers["authorization"] != "Bearer \(token)" {
      throw DriverError(code: .unauthorized, message: "Missing or wrong token")
    }
  }

  private func handler(for request: HTTPRequest) throws(DriverError) -> Handler {
    guard let handler = handlers[Route(request)] else {
      throw DriverError(code: .unknownCommand, message: "\(request.method) \(request.path)")
    }
    return handler
  }

  /// A retry whose first attempt is still running attaches to it instead of running twice.
  private func deduplicating(
    _ commandId: UUID?,
    _ work: @escaping @MainActor () async -> Result<Data, DriverError>
  ) async -> Result<Data, DriverError> {
    guard let commandId else { return await work() }
    if let running = inFlight[commandId] { return await running.value }

    // A task of its own, so a retry can await the same run.
    let task = Task(operation: work)
    inFlight[commandId] = task
    defer { inFlight[commandId] = nil }
    return await task.value
  }
}

/// Handlers are keyed by method + path.
private struct Route: Hashable {
  let method: String
  let path: String

  init(_ command: (some DriverCommand).Type) {
    (method, path) = (command.method.rawValue, command.path)
  }

  init(_ request: HTTPRequest) {
    (method, path) = (request.method, request.path)
  }
}

extension HTTPRequest {
  /// The envelope's `commandId`, if the body has one.
  fileprivate var commandId: UUID? {
    struct Envelope: Decodable { let commandId: UUID }
    return try? JSONDecoder.driver.decode(Envelope.self, from: body).commandId
  }

  fileprivate func payload<P: Codable & Sendable>(as _: P.Type) throws(DriverError) -> P {
    // Commands without a payload may omit the body entirely (e.g. `GET /v1/health`).
    if body.isEmpty, let empty = EmptyPayload() as? P { return empty }
    do {
      return try JSONDecoder.driver.decode(DriverRequest<P>.self, from: body).payload
    } catch {
      throw DriverError(code: .invalidArguments, message: "Bad request body: \(error)")
    }
  }
}

extension DriverError.Code {
  fileprivate var httpStatus: Int {
    switch self {
    case .unauthorized: 401
    case .unknownCommand: 404
    case .invalidArguments: 400
    default: 200
    }
  }
}

extension DriverResponse {
  fileprivate var encoded: Data {
    (try? JSONEncoder.driver.encode(self)) ?? Data()
  }
}

extension HTTPResponse {
  fileprivate static func json(status: Int, _ body: Data) -> HTTPResponse {
    HTTPResponse(status: status, headers: ["Content-Type": "application/json"], body: body)
  }
}
