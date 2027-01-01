import CrampetDriverCore
import Foundation
import Testing

#if canImport(FoundationNetworking)
  import FoundationNetworking
#endif

struct HTTPServerTests {
  @Test func portZeroPicksAFreePort() async throws {
    // Given a server on port zero
    let server = HTTPServer { _ in HTTPResponse(status: 204) }
    #expect(server.port == 0)

    // When it starts
    try await server.start()
    defer { server.stop() }

    // Then it has picked a real port
    #expect(server.port != 0)
  }

  @Test func aRequestReachesTheHandlerAndItsResponseComesBack() async throws {
    // Given a server that echoes the request back
    let server = HTTPServer { request in
      HTTPResponse(
        status: 201,
        headers: [
          "Content-Type": "text/plain", "X-Path": request.path, "X-Method": request.method,
          "X-Token": request.headers["x-token"] ?? "",
        ],
        body: request.body)
    }
    try await server.start()
    defer { server.stop() }
    let url = try #require(URL(string: "http://127.0.0.1:\(server.port)/v1/act?x=1"))
    var request = URLRequest(url: url)
    request.httpMethod = "POST"
    request.setValue("secret", forHTTPHeaderField: "X-Token")
    request.httpBody = Data("hello".utf8)

    // When a POST with a body and a token is sent
    let (data, response) = try await URLSession.shared.data(for: request)

    // Then the status, headers and body come back
    let http = try #require(response as? HTTPURLResponse)
    #expect(http.statusCode == 201)
    #expect(http.value(forHTTPHeaderField: "X-Path") == "/v1/act")
    #expect(http.value(forHTTPHeaderField: "X-Method") == "POST")
    #expect(http.value(forHTTPHeaderField: "X-Token") == "secret")
    #expect(http.value(forHTTPHeaderField: "Content-Length") == "5")
    #expect(String(decoding: data, as: UTF8.self) == "hello")
  }

  @Test func tenConcurrentRequestsAreAnsweredTogether() async throws {
    // Given a handler that takes 500 ms per request
    let server = HTTPServer { request in
      try? await Task.sleep(for: .milliseconds(500))
      return HTTPResponse(status: 200, body: Data(request.path.utf8))
    }
    try await server.start()
    defer { server.stop() }
    let clock = ContinuousClock()
    let start = clock.now

    // When ten requests arrive at once
    let paths = try await withThrowingTaskGroup(of: String.self) { group in
      for index in 0..<10 {
        group.addTask {
          let url = try #require(URL(string: "http://127.0.0.1:\(server.port)/\(index)"))
          let (data, _) = try await URLSession.shared.data(from: url)
          return String(decoding: data, as: UTF8.self)
        }
      }
      return try await group.reduce(into: Set<String>()) { $0.insert($1) }
    }

    // Then each path is answered, and the batch takes well under the serial time
    #expect(paths == Set((0..<10).map { "/\($0)" }))
    // Answered one after another, the ten requests take 5 s; 2.5 s leaves room for a loaded machine.
    #expect(clock.now - start < .milliseconds(2500))
  }

  @Test func stopClosesTheListener() async throws {
    // Given a running server
    let server = HTTPServer { _ in HTTPResponse(status: 200) }
    try await server.start()
    let url = try #require(URL(string: "http://127.0.0.1:\(server.port)/"))
    _ = try await URLSession.shared.data(from: url)

    // When it is stopped
    server.stop()
    try await Task.sleep(for: .milliseconds(100))

    // Then new connections are refused
    let session = URLSession(configuration: .ephemeral)
    await #expect(throws: URLError.self) { try await session.data(from: url) }
  }

  @Test func headerNamesAreLowercasedAndRepeatsAreJoined() {
    // Given a request with mixed-case header names, one repeated
    let request = HTTPRequest(
      method: "GET", path: "/", headers: ["Accept": "a", "accept": "b", "X-Id": "1"])

    // When / Then the names are lowercased and the repeats joined
    #expect(request.headers["x-id"] == "1")
    #expect(request.headers["accept"]?.split(separator: ", ").sorted() == ["a", "b"])
  }
}
