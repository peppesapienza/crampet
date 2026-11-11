import CrampetHTTP
import CrampetPrimitives
import Foundation
import MCP

/// Where an agent reaches one tool session: an MCP endpoint and the bearer token it requires.
public struct ToolEndpoint: Hashable, Sendable {
  public let sessionID: String
  /// `http://127.0.0.1:<port>/mcp/<sessionID>`.
  public let url: URL
  public let token: String
}

/// Serves agent tools over MCP on 127.0.0.1. Each tool session gets its own MCP server, path and
/// bearer token, so an agent can only reach the tools of its session. Uses the SDK's stateless HTTP
/// transport: one JSON response per POST, no SSE stream (GET is 405, which MCP allows).
public actor AgentToolServer {
  private struct Session {
    let token: String
    var server: Server
    var transport: StatelessHTTPServerTransport
    /// Whether a client has initialized `server`, which then refuses another `initialize`.
    var isInitialized = false
    /// A new MCP server on the session's tools.
    let serve: @Sendable () async throws -> (Server, StatelessHTTPServerTransport)
  }

  private let name: String
  private let version: String
  private var http: HTTPServer?
  private var sessions: [String: Session] = [:]

  /// - Parameters:
  ///   - name: The server name agents see; Claude Code prefixes tool names with its config key, not
  ///     this.
  public init(name: String = "crampet", version: String = "0.1.0") {
    self.name = name
    self.version = version
  }

  /// Opens a tool session serving `tools`, starting the HTTP listener on first use. Every result,
  /// errors included, is redacted of the secrets in `scope` at the time it's returned, whichever
  /// tool returned it (boundary 7); a screenshot's image can't be. With a `budget`, a call past it
  /// is refused before its tool runs.
  ///
  /// - Throws: `INVALID_ARGS` when two tools share a name.
  public func openSession(
    _ tools: [AgentTool], scope: SecretScope, budget: ToolBudget? = nil
  ) async throws -> ToolEndpoint {
    let byName = try [String: AgentTool](tools.map { ($0.name, $0) }) { first, _ in
      throw CrampetError(code: .invalidArguments, message: "Two tools are named `\(first.name)`")
    }
    let http = try await listening()
    let id = UUID().uuidString.lowercased()
    let token = String.randomToken()

    let (name, version) = (name, version)
    let serve: @Sendable () async throws -> (Server, StatelessHTTPServerTransport) = {
      let server = Server(
        name: name, version: version, capabilities: .init(tools: .init(listChanged: false)))
      await server.withMethodHandler(ListTools.self) { _ in
        ListTools.Result(tools: tools.map(\.definition))
      }
      await server.withMethodHandler(CallTool.self) { call in
        guard let tool = byName[call.name] else {
          return ToolOutput.error("Unknown tool `\(call.name)`").result
        }
        if !tool.endsTurn, let refusal = budget?.refusal {
          return ToolOutput.error(refusal.description).result
        }
        let output = await tool(call.arguments ?? [:])
        // Read after the call: `fill_secret` adds to the scope while it runs.
        return output.redacting(scope.redaction).result
      }
      let transport = StatelessHTTPServerTransport()
      try await server.start(transport: transport)
      return (server, transport)
    }
    let (server, transport) = try await serve()
    sessions[id] = Session(token: token, server: server, transport: transport, serve: serve)

    return ToolEndpoint(
      sessionID: id, url: URL(string: "http://127.0.0.1:\(http.port)/mcp/\(id)")!, token: token)
  }

  /// Closes a tool session; later calls to its endpoint get 404.
  public func closeSession(_ endpoint: ToolEndpoint) async {
    guard let session = sessions.removeValue(forKey: endpoint.sessionID) else { return }
    await session.server.stop()
  }

  /// Closes every session and stops listening.
  public func stop() async {
    for session in sessions.values { await session.server.stop() }
    sessions = [:]
    http?.stop()
    http = nil
  }

  private func listening() async throws -> HTTPServer {
    if let http { return http }
    let http = HTTPServer { [weak self] request in
      await self?.respond(to: request) ?? HTTPResponse(status: 503)
    }
    try await http.start()
    self.http = http
    return http
  }

  private func respond(to request: CrampetHTTP.HTTPRequest) async -> CrampetHTTP.HTTPResponse {
    let parts = request.path.split(separator: "/")
    guard parts.count == 2, parts[0] == "mcp", let session = sessions[String(parts[1])] else {
      return HTTPResponse(status: 404)
    }
    guard request.headers["authorization"] == "Bearer \(session.token)" else {
      return HTTPResponse(status: 401)
    }
    let id = String(parts[1])
    var transport = session.transport
    if request.isInitialize {
      // Each `claude` invocation is a client of its own: a resumed Operator turn (`--resume`)
      // initializes again, which the SDK's server refuses once it's initialized. It gets a new
      // server on the same tools, path and token; the session's state is in the tools.
      if session.isInitialized {
        let fresh: (server: Server, transport: StatelessHTTPServerTransport)
        do {
          fresh = try await session.serve()
        } catch {
          return HTTPResponse(status: 500)
        }
        // Read again after the suspension: `closeSession`, or another client's initialize, may
        // have run meanwhile. Whichever server is there now is the one replaced.
        guard var current = sessions[id] else {
          await fresh.server.stop()
          return HTTPResponse(status: 404)
        }
        let replaced = current.server
        (current.server, current.transport) = fresh
        sessions[id] = current
        transport = fresh.transport
        await replaced.stop()
      } else {
        sessions[id]?.isInitialized = true
      }
    }
    let response = await transport.handleRequest(
      MCP.HTTPRequest(
        method: request.method, headers: request.headers, body: request.body, path: request.path))
    return HTTPResponse(
      status: response.statusCode, headers: response.headers, body: response.bodyData ?? Data())
  }
}

extension CrampetHTTP.HTTPRequest {
  /// Whether it's an MCP `initialize` request: a client starting.
  fileprivate var isInitialize: Bool {
    guard method == "POST",
      let message = try? JSONSerialization.jsonObject(with: body) as? [String: Any]
    else { return false }
    return message["method"] as? String == Initialize.name
  }
}

extension String {
  /// 32 random bytes as lowercase hex, for bearer tokens.
  fileprivate static func randomToken() -> String {
    var generator = SystemRandomNumberGenerator()
    return (0..<32).map { _ in
      String(format: "%02x", UInt8.random(in: .min ... .max, using: &generator))
    }
    .joined()
  }
}

extension ToolEndpoint: CustomStringConvertible, CustomDebugStringConvertible, CustomReflectable {
  /// Leaves out the token, so logs and test failures can't leak it.
  public var description: String { "ToolEndpoint(url: \(url), token: <redacted>)" }
  public var debugDescription: String { description }
  public var customMirror: Mirror {
    Mirror(self, children: ["sessionID": sessionID, "url": url])
  }
}
