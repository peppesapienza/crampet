import Foundation

public struct HTTPRequest: Sendable {
  public var method: String
  public var path: String
  /// Keys are lowercased.
  public var headers: [String: String]
  public var body: Data

  public init(method: String, path: String, headers: [String: String] = [:], body: Data = Data()) {
    self.method = method
    self.path = path
    self.headers = headers
    self.body = body
  }
}

public struct HTTPResponse: Sendable {
  public var status: Int
  public var body: Data

  public init(status: Int, body: Data) {
    self.status = status
    self.body = body
  }
}

#if canImport(Network)
  import Network

  /// Minimal HTTP/1.1 server: loopback only, one request per connection, bodies sized by Content-Length.
  public final class HTTPServer: @unchecked Sendable {
    // All mutable state is confined to `queue`.
    private let queue = DispatchQueue(label: "dev.crampet.driver.http")
    private let listener: NWListener
    private let handler: @Sendable (HTTPRequest) async -> HTTPResponse
    private static let maxRequestSize = 16 << 20

    public init(port: UInt16, handler: @escaping @Sendable (HTTPRequest) async -> HTTPResponse)
      throws
    {
      guard let port = NWEndpoint.Port(rawValue: port) else {
        throw URLError(.badURL)
      }
      let parameters = NWParameters.tcp
      parameters.requiredInterfaceType = .loopback
      parameters.allowLocalEndpointReuse = true
      listener = try NWListener(using: parameters, on: port)
      self.handler = handler
    }

    public func start() async throws {
      try await withCheckedThrowingContinuation {
        (continuation: CheckedContinuation<Void, Error>) in
        nonisolated(unsafe) var resumed = false
        listener.stateUpdateHandler = { state in
          guard !resumed else { return }
          switch state {
          case .ready:
            resumed = true
            continuation.resume()
          case .failed(let error):
            resumed = true
            continuation.resume(throwing: error)
          default:
            break
          }
        }
        listener.newConnectionHandler = { [weak self] connection in
          self?.accept(connection)
        }
        listener.start(queue: queue)
      }
    }

    public func stop() {
      listener.cancel()
    }

    private func accept(_ connection: NWConnection) {
      connection.start(queue: queue)
      receive(on: connection, buffer: Data())
    }

    private func receive(on connection: NWConnection, buffer: Data) {
      connection.receive(minimumIncompleteLength: 1, maximumLength: 64 << 10) {
        [weak self] data, _, isComplete, error in
        guard let self else { return }
        var buffer = buffer
        if let data { buffer.append(data) }
        guard error == nil, buffer.count <= Self.maxRequestSize else {
          connection.cancel()
          return
        }
        switch HTTPRequest.parse(buffer) {
        case .complete(let request):
          let handler = self.handler
          Task {
            self.send(await handler(request), on: connection)
          }
        case .incomplete where !isComplete:
          self.receive(on: connection, buffer: buffer)
        case .incomplete, .invalid:
          self.send(HTTPResponse(status: 400, body: Data()), on: connection)
        }
      }
    }

    private func send(_ response: HTTPResponse, on connection: NWConnection) {
      connection.send(
        content: response.serialized(),
        completion: .contentProcessed { _ in connection.cancel() }
      )
    }
  }
#endif

extension HTTPRequest {
  enum ParseResult {
    case complete(HTTPRequest)
    case incomplete
    case invalid
  }

  static func parse(_ buffer: Data) -> ParseResult {
    guard let headerEnd = buffer.firstRange(of: Data("\r\n\r\n".utf8)) else { return .incomplete }
    guard let head = String(data: buffer[buffer.startIndex..<headerEnd.lowerBound], encoding: .utf8)
    else { return .invalid }

    var lines = head.components(separatedBy: "\r\n")
    let requestLine = lines.removeFirst().split(separator: " ")
    guard requestLine.count == 3 else { return .invalid }

    var headers: [String: String] = [:]
    for line in lines {
      guard let colon = line.firstIndex(of: ":") else { return .invalid }
      headers[line[..<colon].lowercased()] =
        line[line.index(after: colon)...].trimmingCharacters(in: .whitespaces)
    }

    guard let length = Int(headers["content-length"] ?? "0"), length >= 0 else { return .invalid }
    let bodyStart = headerEnd.upperBound
    guard buffer.endIndex - bodyStart >= length else { return .incomplete }

    let target = requestLine[1]
    let path = target.split(separator: "?", maxSplits: 1).first.map(String.init) ?? String(target)
    return .complete(
      HTTPRequest(
        method: String(requestLine[0]),
        path: path,
        headers: headers,
        body: buffer.subdata(in: bodyStart..<bodyStart + length)
      )
    )
  }
}

extension HTTPResponse {
  func serialized() -> Data {
    let reason =
      switch status {
      case 200: "OK"
      case 400: "Bad Request"
      case 401: "Unauthorized"
      case 404: "Not Found"
      default: "Internal Server Error"
      }
    let head = [
      "HTTP/1.1 \(status) \(reason)",
      "Content-Type: application/json",
      "Content-Length: \(body.count)",
      "Connection: close",
    ]
    var data = Data((head.joined(separator: "\r\n") + "\r\n\r\n").utf8)
    data.append(body)
    return data
  }
}
