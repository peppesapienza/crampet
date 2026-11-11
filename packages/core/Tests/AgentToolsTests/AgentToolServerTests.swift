import CrampetAgentTools
import CrampetPrimitives
import Foundation
import MCP
import Testing

#if canImport(FoundationNetworking)
  import FoundationNetworking
#endif

/// `AgentToolServer` end to end over HTTP, with the MCP SDK's own client.
struct AgentToolServerTests {
  struct EchoArguments: Decodable, Sendable {
    let text: String
  }

  static let echo = try! AgentTool(
    name: "echo",
    description: "Returns the text it's given.",
    inputSchema: #"""
      {"type":"object","properties":{"text":{"type":"string"}},"required":["text"],
       "additionalProperties":false}
      """#,
    arguments: EchoArguments.self
  ) { arguments in
    .text(arguments.text)
  }

  static let fail = try! AgentTool(
    name: "fail", description: "Always fails.", inputSchema: #"{"type":"object"}"#,
    arguments: [String: String].self
  ) { _ in
    throw CrampetError(code: .targetNotFound, message: "No element matches", hint: "Call observe")
  }

  static let picture = try! AgentTool(
    name: "picture", description: "Returns an image.", inputSchema: #"{"type":"object"}"#,
    arguments: [String: String].self
  ) { _ in
    ToolOutput(text: "A pixel", image: .init(data: Data([1, 2, 3]), mimeType: "image/png"))
  }

  @Test func servesToolsToAnMCPClient() async throws {
    let server = AgentToolServer()
    defer { Task { await server.stop() } }
    let endpoint = try await server.openSession(
      [Self.echo, Self.fail, Self.picture], scope: SecretScope())
    #expect(endpoint.url.absoluteString.hasPrefix("http://127.0.0.1:"))
    #expect(endpoint.url.path == "/mcp/\(endpoint.sessionID)")

    let client = try await Client.connected(to: endpoint)
    let tools = try await client.listTools().tools
    #expect(tools.map(\.name) == ["echo", "fail", "picture"])
    #expect(tools[0].inputSchema.objectValue?["additionalProperties"] == false)

    let echoed = try await client.callTool(name: "echo", arguments: ["text": "hi"])
    #expect(echoed.content == [.text(text: "hi", annotations: nil, _meta: nil)])
    #expect(echoed.isError != true)

    let failed = try await client.callTool(name: "fail", arguments: [:])
    #expect(failed.isError == true)
    #expect(failed.content.first?.text?.contains("TARGET_NOT_FOUND") == true)

    let invalid = try await client.callTool(name: "echo", arguments: ["text": 3])
    #expect(invalid.isError == true)

    let unknown = try await client.callTool(name: "nope", arguments: [:])
    #expect(unknown.isError == true)

    let picture = try await client.callTool(name: "picture", arguments: [:])
    #expect(
      picture.content.last
        == .image(
          data: Data([1, 2, 3]).base64EncodedString(), mimeType: "image/png", annotations: nil,
          _meta: nil))
  }

  @Test func sessionsAreIsolatedByPathAndToken() async throws {
    let server = AgentToolServer()
    defer { Task { await server.stop() } }
    let first = try await server.openSession([Self.echo], scope: SecretScope())
    let second = try await server.openSession([Self.fail], scope: SecretScope())
    #expect(first.url.port == second.url.port)
    #expect(first.token != second.token)

    #expect(try await Self.post(to: first.url, token: first.token) == 200)
    #expect(try await Self.post(to: first.url, token: second.token) == 401)
    #expect(try await Self.post(to: first.url, token: nil) == 401)
    #expect(
      try await Self.post(
        to: first.url.deletingLastPathComponent().appending(path: "x"), token: nil)
        == 404)

    await server.closeSession(first)
    #expect(try await Self.post(to: first.url, token: first.token) == 404)
    #expect(try await Self.post(to: second.url, token: second.token) == 200)
  }

  @Test func aClientCanInitializeASessionAgain() async throws {
    // Each `claude` invocation of a resumed Operator connects anew to the same endpoint.
    let server = AgentToolServer()
    defer { Task { await server.stop() } }
    let endpoint = try await server.openSession([Self.echo], scope: SecretScope())
    for text in ["first", "second"] {
      let client = try await Client.connected(to: endpoint)
      let echoed = try await client.callTool(name: "echo", arguments: ["text": .string(text)])
      #expect(echoed.content == [.text(text: text, annotations: nil, _meta: nil)])
      await client.disconnect()
    }
  }

  @Test func printingAnEndpointNeverShowsItsToken() async throws {
    let server = AgentToolServer()
    defer { Task { await server.stop() } }
    let endpoint = try await server.openSession([Self.echo], scope: SecretScope())
    var dumped = ""
    dump(endpoint, to: &dumped)
    for printed in [String(describing: endpoint), String(reflecting: endpoint), dumped] {
      #expect(!printed.contains(endpoint.token))
    }
  }

  @Test func duplicateToolNamesAreRejected() async throws {
    let server = AgentToolServer()
    let error = await #expect(throws: CrampetError.self) {
      try await server.openSession([Self.echo, Self.echo], scope: SecretScope())
    }
    #expect(error?.code == .invalidArguments)
  }

  @Test func schemaMustBeAnObject() {
    #expect(throws: CrampetError.self) {
      try AgentTool(name: "x", description: "", inputSchema: "[]", arguments: [String: String].self)
      {
        _ in .text("")
      }
    }
  }

  // MARK: - Helpers

  /// POSTs an `initialize` request and returns the status code.
  static func post(to url: URL, token: String?) async throws -> Int {
    var request = URLRequest(url: url)
    request.httpMethod = "POST"
    request.setValue("application/json", forHTTPHeaderField: "Content-Type")
    request.setValue("application/json, text/event-stream", forHTTPHeaderField: "Accept")
    if let token { request.setValue("Bearer \(token)", forHTTPHeaderField: "Authorization") }
    request.httpBody = Data(
      #"""
      {"jsonrpc":"2.0","id":1,"method":"initialize","params":{"protocolVersion":"2025-06-18",
       "capabilities":{},"clientInfo":{"name":"test","version":"1"}}}
      """#.utf8)
    let (_, response) = try await URLSession.shared.data(for: request)
    return try #require(response as? HTTPURLResponse).statusCode
  }
}
