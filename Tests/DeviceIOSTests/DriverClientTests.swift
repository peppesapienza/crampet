import CrampetDriver
import CrampetHTTP
import CrampetPrimitives
import Foundation
import Testing

@testable import CrampetDeviceIOS

/// `DriverClient` against the real driver-side `HTTPServer` + `DriverRouter` on 127.0.0.1.
@MainActor
struct DriverClientTests {
  static let token = "secret"

  @Test func printingNeverShowsTheToken() {
    let client = DriverClient(port: 1, token: Self.token)
    var dumped = ""
    dump(client, to: &dumped)
    for printed in [String(describing: client), String(reflecting: client), dumped] {
      #expect(!printed.contains(Self.token))
    }
  }

  @Test func healthSucceeds() async throws {
    try await withDriver { router in
      router.handle(.health) { _ in Self.health }
    } run: { port in
      let health = try await DriverClient(port: port, token: Self.token).send(.health)
      #expect(health == Self.health)
    }
  }

  @Test func payloadsReachTheHandler() async throws {
    try await withDriver { router in
      router.handle(.appState) { payload in AppStatus(appId: payload.appId, state: .foreground) }
    } run: { port in
      let status = try await DriverClient(port: port, token: Self.token)
        .send(.appState, AppPayload(appId: "dev.crampet.fixtures.sampleapp"))
      #expect(status == AppStatus(appId: "dev.crampet.fixtures.sampleapp", state: .foreground))
    }
  }

  @Test func driverErrorsMapToCrampetErrors() async throws {
    try await withDriver { router in
      router.handle(.act) { _ throws(DriverError) in
        throw DriverError(code: .targetNotFound, message: "No match", hint: "Observe again")
      }
    } run: { port in
      let error = await #expect(throws: CrampetError.self) {
        try await DriverClient(port: port, token: Self.token).send(.act, Self.tap)
      }
      #expect(
        error == CrampetError(code: .targetNotFound, message: "No match", hint: "Observe again"))
    }
  }

  @Test func wrongTokenIsDriverUnavailable() async throws {
    try await withDriver { router in
      router.handle(.health) { _ in Self.health }
    } run: { port in
      let error = await #expect(throws: CrampetError.self) {
        try await DriverClient(port: port, token: "wrong").send(.health)
      }
      #expect(error?.code == .driverUnavailable)
      #expect(error?.message.contains("rejected the token") == true)
    }
  }

  @Test func emptyPayloadCommands() async throws {
    var shutdowns = 0
    try await withDriver { router in
      router.handle(.shutdown) { _ in
        shutdowns += 1
        return EmptyPayload()
      }
    } run: { port in
      let client = DriverClient(port: port, token: Self.token)
      let shutdown = try await client.send(.shutdown)
      #expect(shutdown == EmptyPayload())
      #expect(shutdowns == 1)

      // A protocol command this driver doesn't handle: 404 `UNKNOWN_COMMAND`.
      let error = await #expect(throws: CrampetError.self) { try await client.send(.screenshot) }
      #expect(error?.code == .driverProtocolMismatch)
    }
  }

  @Test func retryWithTheSameCommandIdAttachesToTheRunningAttempt() async throws {
    var calls = 0
    try await withDriver { router in
      router.handle(.act) { _ in
        calls += 1
        try? await Task.sleep(for: .milliseconds(200))
        return Self.tapped
      }
    } run: { port in
      let client = DriverClient(port: port, token: Self.token)
      let id = UUID()
      async let first = client.send(.act, Self.tap, commandId: id)
      async let retry = client.send(.act, Self.tap, commandId: id)
      #expect(try await [first, retry] == [Self.tapped, Self.tapped])
      #expect(calls == 1)

      _ = try await client.send(.act, Self.tap)
      #expect(calls == 2, "a fresh call gets a fresh commandId")
    }
  }

  @Test func slowDriverIsTimeout() async throws {
    try await withDriver { router in
      router.handle(.health) { _ in
        try? await Task.sleep(for: .seconds(2))
        return Self.health
      }
    } run: { port in
      let error = await #expect(throws: CrampetError.self) {
        try await DriverClient(port: port, token: Self.token)
          .send(.health, timeout: .milliseconds(300))
      }
      #expect(error?.code == .timeout)
    }
  }

  @Test func unexpectedBodyIsProtocolMismatch() async throws {
    let port = try LoopbackPort.free()
    let server = HTTPServer(port: port) { _ in
      HTTPResponse(status: 200, body: Data("<html>".utf8))
    }
    try await server.start()
    defer { server.stop() }

    let error = await #expect(throws: CrampetError.self) {
      try await DriverClient(port: port, token: Self.token).send(.health)
    }
    #expect(error?.code == .driverProtocolMismatch)
  }

  @Test func noDriverIsDriverUnavailable() async throws {
    let port = try LoopbackPort.free()
    let error = await #expect(throws: CrampetError.self) {
      try await DriverClient(port: port, token: Self.token).send(.health)
    }
    #expect(error?.code == .driverUnavailable)
  }

  // MARK: - Helpers

  static let health = HealthInfo(
    driverVersion: "test", platform: .ios, osVersion: "27.0", deviceName: "Test", uptimeMs: 1,
    supportedCommands: ["/v1/health"])
  static let tap = ActPayload(
    appId: "app", target: .element(query: .identifier("id"), expectedFrame: nil), action: .tap)
  static let tapped = ActResult(method: .element, resolvedFrame: nil, matches: 1, durationMs: 1)

  func withDriver(
    _ configure: (DriverRouter) -> Void,
    run body: (UInt16) async throws -> Void
  ) async throws {
    let router = DriverRouter(token: Self.token)
    configure(router)
    let port = try LoopbackPort.free()
    let server = HTTPServer(port: port) { request in await router.respond(to: request) }
    try await server.start()
    defer { server.stop() }
    try await body(port)
  }
}
