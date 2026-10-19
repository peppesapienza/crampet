import CrampetHTTP
import Foundation
import Synchronization

/// Maps HTTP requests to typed command handlers: auth, routing, `commandId` dedup, and the JSON
/// envelope (or a raw body, for a `DriverRawCommand`). Command outcomes (including `DriverError`s)
/// are HTTP 200; only transport problems (auth, unregistered command, malformed body) use 4xx.
///
/// `@MainActor` on purpose, an exception to "library code is never MainActor": handlers drive
/// XCTest, which is main-thread only. Raw commands are the exception: they're served off the main
/// actor, so a frame never waits for a command to give the main thread back (#141).
@MainActor
public final class DriverRouter {
  private typealias Handler = @MainActor (HTTPRequest) async -> Result<HTTPResponse, DriverError>
  // Not `throws(DriverError)`: Swift 6.4 crashes emitting a typed-throws `@Sendable` async closure.
  private typealias RawHandler = @Sendable (HTTPRequest) async -> Result<HTTPResponse, DriverError>

  private let token: String?
  private var handlers: [Route: Handler] = [:]
  private nonisolated let rawHandlers = Mutex<[Route: RawHandler]>([:])
  private var inFlight: [UUID: Task<Result<HTTPResponse, DriverError>, Never>] = [:]
  private var runningCommands = 0
  private var idleWaiters: [CheckedContinuation<Void, Never>] = []

  /// Whether a command is running, one suspended at an `await` included. Raw commands don't count.
  public var isRunningCommand: Bool { runningCommands > 0 }

  /// Paths of the registered commands, sorted; what `health` reports as `supportedCommands`.
  public var supportedCommands: [String] {
    (handlers.keys.map(\.path) + rawHandlers.withLock { $0.keys.map(\.path) }).sorted()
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
    handlers[Route(C.self)] = { request in
      do throws(DriverError) {
        let payload = try request.payload(as: C.Payload.self)
        return .success(.json(status: 200, DriverResponse.success(try await body(payload)).encoded))
      } catch {
        return .failure(error)
      }
    }
  }

  /// Registers (or replaces) the handler for a command that answers raw bytes. It runs off the main
  /// actor, without `commandId` dedup: a raw command only reads, so a retry just reads again.
  public func handle<C: DriverRawCommand>(
    _ command: C,
    _ body: @escaping @Sendable (C.Payload) async throws(DriverError) -> C.Result
  ) {
    rawHandlers.withLock {
      $0[Route(C.self)] = { request in
        do throws(DriverError) {
          let result = try await body(try request.payload(as: C.Payload.self))
          return .success(
            HTTPResponse(
              status: 200,
              headers: result.headers.merging(["Content-Type": C.Result.contentType]) { $1 },
              body: result.body))
        } catch {
          return .failure(error)
        }
      }
    }
  }

  /// Runs `body` once no command is running, with no suspension point in between, so no command
  /// starts while it runs. The main-actor frame fallback captures here.
  public func whenIdle<T>(_ body: () -> T) async -> T {
    while isRunningCommand {
      await withCheckedContinuation { idleWaiters.append($0) }
    }
    return body()
  }

  /// Off the main actor until the request turns out to be a command (not a raw one).
  public nonisolated func respond(to request: HTTPRequest) async -> HTTPResponse {
    do throws(DriverError) {
      try authorize(request)
      if let raw = rawHandlers.withLock({ $0[Route(request)] }) {
        return try await raw(request).get()
      }
      return try await respondToCommand(request)
    } catch {
      return .json(
        status: error.code.httpStatus, DriverResponse<EmptyPayload>.failure(error).encoded)
    }
  }

  private func respondToCommand(_ request: HTTPRequest) async throws(DriverError) -> HTTPResponse {
    guard let handler = handlers[Route(request)] else {
      throw DriverError(code: .unknownCommand, message: "\(request.method) \(request.path)")
    }
    runningCommands += 1
    defer { finishCommand() }
    return try await deduplicating(request.commandId) { await handler(request) }.get()
  }

  private nonisolated func authorize(_ request: HTTPRequest) throws(DriverError) {
    if let token, request.headers["authorization"] != "Bearer \(token)" {
      throw DriverError(code: .unauthorized, message: "Missing or wrong token")
    }
  }

  private func finishCommand() {
    runningCommands -= 1
    guard runningCommands == 0 else { return }
    let waiters = idleWaiters
    idleWaiters = []
    for waiter in waiters { waiter.resume() }
  }

  /// A retry whose first attempt is still running attaches to it instead of running twice.
  private func deduplicating(
    _ commandId: UUID?,
    _ work: @escaping @MainActor () async -> Result<HTTPResponse, DriverError>
  ) async -> Result<HTTPResponse, DriverError> {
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

  init(_ command: (some DriverEndpoint).Type) {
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
