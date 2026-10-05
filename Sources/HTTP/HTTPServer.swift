import Foundation
import NIOCore
import NIOHTTP1
import NIOPosix
import Synchronization

/// An HTTP/1.1 server on 127.0.0.1 that answers every request with one async handler.
///
/// Requests are read whole (up to `maxRequestSize`) before the handler runs. Connections are kept
/// alive when the client asks for it; requests on one connection are answered in order.
public final class HTTPServer: Sendable {
  public typealias Handler = @Sendable (HTTPRequest) async -> HTTPResponse
  typealias Connection = NIOAsyncChannel<NIOHTTPServerRequestFull, HTTPServerResponsePart>

  /// The largest request body accepted; bigger ones get 413 and the connection is closed.
  public static let maxRequestSize = 16 << 20

  private struct Listening {
    let channel: any Channel
    let serving: Task<Void, Never>
    let port: UInt16
  }

  private let requestedPort: UInt16
  private let handler: Handler
  private let listening = Mutex<Listening?>(nil)

  /// - Parameter port: The port to listen on; 0 lets the system pick one (read it from `port`).
  public init(port: UInt16 = 0, handler: @escaping Handler) {
    self.requestedPort = port
    self.handler = handler
  }

  /// The port the server listens on once `start` has returned; before that, the requested port.
  public var port: UInt16 { listening.withLock { $0?.port } ?? requestedPort }

  /// Binds to 127.0.0.1 and starts serving in the background; returns once it's listening.
  public func start() async throws {
    let server = try await ServerBootstrap(group: MultiThreadedEventLoopGroup.singleton)
      .serverChannelOption(.socketOption(.so_reuseaddr), value: 1)
      .bind(host: "127.0.0.1", port: Int(requestedPort)) { channel in
        channel.eventLoop.makeCompletedFuture {
          try channel.pipeline.syncOperations.configureHTTPServerPipeline()
          try channel.pipeline.syncOperations.addHandler(
            NIOHTTPServerRequestAggregator(maxContentLength: Self.maxRequestSize))
          return try Connection(wrappingChannelSynchronously: channel)
        }
      }
    let port = UInt16(server.channel.localAddress?.port ?? Int(requestedPort))
    let handler = handler
    // Serves until `stop()`, long after this call returns.
    let serving = Task<Void, Never> {
      try? await server.executeThenClose { connections in
        await withDiscardingTaskGroup { group in
          do {
            for try await connection in connections {
              group.addTask { await connection.serve(handler) }
            }
          } catch {}
          group.cancelAll()
        }
      }
    }
    listening.withLock { $0 = Listening(channel: server.channel, serving: serving, port: port) }
  }

  /// Stops listening and drops open connections. Doesn't wait for the socket to close.
  public func stop() {
    guard let listening = listening.withLock({ $0.take() }) else { return }
    listening.channel.close(promise: nil)
    listening.serving.cancel()
  }
}

extension NIOAsyncChannel<NIOHTTPServerRequestFull, HTTPServerResponsePart> {
  /// Answers the connection's requests in order until the client closes it or doesn't ask for
  /// keep-alive.
  fileprivate func serve(_ handler: HTTPServer.Handler) async {
    try? await executeThenClose { requests, responses in
      for try await request in requests {
        let keepAlive = request.head.isKeepAlive
        let response = await handler(HTTPRequest(request))
        try await responses.write(.head(response.head(keepAlive: keepAlive)))
        try await responses.write(.body(.byteBuffer(ByteBuffer(bytes: response.body))))
        try await responses.write(.end(nil))
        if !keepAlive { return }
      }
    }
  }
}

extension HTTPRequest {
  fileprivate init(_ request: NIOHTTPServerRequestFull) {
    let target = request.head.uri
    self.init(
      method: request.head.method.rawValue,
      path: target.split(separator: "?", maxSplits: 1).first.map(String.init) ?? target,
      headers: Dictionary(request.head.headers.map { ($0.name, $0.value) }) { $0 + ", " + $1 },
      body: request.body.map { Data($0.readableBytesView) } ?? Data()
    )
  }
}

extension HTTPResponse {
  fileprivate func head(keepAlive: Bool) -> HTTPResponseHead {
    var fields = HTTPHeaders(headers.map { ($0.key, $0.value) })
    fields.replaceOrAdd(name: "Content-Length", value: String(body.count))
    fields.replaceOrAdd(name: "Connection", value: keepAlive ? "keep-alive" : "close")
    return HTTPResponseHead(
      version: .http1_1, status: HTTPResponseStatus(statusCode: status), headers: fields)
  }
}
