import CrampetDriver
import CrampetHTTP
import Foundation
import Synchronization
import Testing

@MainActor
struct DriverRouterTests {
  let token = "secret"

  @Test func missingOrWrongTokenIsUnauthorized() async throws {
    let router = DriverRouter(token: token)
    router.handle(.health) { _ in Self.health }

    for headers in [[:], ["authorization": "Bearer wrong"]] {
      let response = await router.respond(
        to: HTTPRequest(method: "GET", path: "/v1/health", headers: headers))
      #expect(response.status == 401)
      #expect(try response.errorCode == .unauthorized)
    }
  }

  @Test func unknownPathIsUnknownCommand() async throws {
    let response = await DriverRouter(token: token).respond(to: request("GET", "/v1/nope"))
    #expect(response.status == 404)
    #expect(try response.errorCode == .unknownCommand)
  }

  @Test func malformedBodyIsInvalidArguments() async throws {
    let router = DriverRouter(token: token)
    router.handle(.act) { _ in Self.tapped }

    let response = await router.respond(to: request("POST", "/v1/act", body: Data("{".utf8)))
    #expect(response.status == 400)
    #expect(try response.errorCode == .invalidArguments)
  }

  @Test func queryWithoutIdentityKeyIsInvalidArguments() async throws {
    let router = DriverRouter(token: token)
    var calls = 0
    router.handle(.act) { _ in
      calls += 1
      return Self.tapped
    }

    let body =
      #"{"commandId":"00000000-0000-0000-0000-000000000001","payload":{"action":{"tap":{}},"#
      + #""allowCoordinateFallback":true,"appId":"app","maxFrameDrift":24,"#
      + #""target":{"element":{"query":{"index":0}}},"timeoutMs":3000}}"#
    let response = await router.respond(to: request("POST", "/v1/act", body: Data(body.utf8)))
    #expect(response.status == 400)
    let error = try response.envelope(EmptyPayload.self).error
    #expect(error?.code == .invalidArguments)
    #expect(error?.message.contains("ElementQuery needs identifier, label or text") == true)
    #expect(calls == 0)
  }

  @Test func emptyBodyIsAcceptedForEmptyPayloadCommands() async throws {
    let router = DriverRouter(token: token)
    router.handle(.health) { _ in Self.health }

    let response = await router.respond(to: request("GET", "/v1/health"))
    #expect(response.status == 200)
    let decoded = try response.envelope(HealthInfo.self)
    #expect(decoded.ok)
    #expect(decoded.data?.driverVersion == "test")
  }

  @Test func unregisteredProtocolCommandIsUnknownCommand() async throws {
    let response = await DriverRouter(token: token).respond(to: request("GET", "/v1/health"))
    #expect(response.status == 404)
    #expect(try response.errorCode == .unknownCommand)
  }

  @Test func supportedCommandsListsTheRegisteredPathsSorted() {
    let router = DriverRouter(token: token)
    #expect(router.supportedCommands.isEmpty)

    router.handle(.shutdown) { _ in EmptyPayload() }
    router.handle(.act) { _ in Self.tapped }
    router.handle(.health) { _ in Self.health }
    router.handle(.act) { _ in Self.tapped }
    #expect(router.supportedCommands == ["/v1/act", "/v1/health", "/v1/shutdown"])
  }

  @Test func handlerSuccessAndFailureUseTheEnvelope() async throws {
    let router = DriverRouter(token: token)
    router.handle(.act) { payload throws(DriverError) in
      guard payload.appId == "ok" else {
        throw DriverError(code: .targetNotFound, message: "nothing there")
      }
      return Self.tapped
    }

    let success = await router.respond(to: try act(appId: "ok"))
    #expect(success.status == 200)
    let result = try success.envelope(ActResult.self)
    #expect(result.ok && result.error == nil)
    #expect(result.data?.method == .element)

    let failure = await router.respond(to: try act(appId: "missing"))
    #expect(failure.status == 200)
    let error = try failure.envelope(ActResult.self)
    #expect(!error.ok && error.data == nil)
    #expect(error.error?.code == .targetNotFound)
    #expect(error.error?.message == "nothing there")
  }

  @Test func concurrentRequestsWithTheSameCommandIdRunTheHandlerOnce() async throws {
    let router = DriverRouter(token: token)
    var calls = 0
    router.handle(.act) { _ in
      calls += 1
      try? await Task.sleep(for: .milliseconds(50))
      return Self.tapped
    }

    let request = try act(appId: "app", commandId: UUID())
    async let first = router.respond(to: request)
    async let second = router.respond(to: request)
    let responses = await [first, second]

    #expect(calls == 1)
    #expect(responses.map(\.body) == [responses[0].body, responses[0].body])
    #expect(try responses[1].envelope(ActResult.self).ok)

    _ = await router.respond(to: request)
    #expect(calls == 2, "the journal only dedups in-flight commands")
  }

  @Test func rawCommandAnswersItsBytesWithHeaders() async throws {
    let router = DriverRouter(token: token)
    router.handle(.screenFrame) { payload in
      Self.frame(capture: payload.capture)
    }

    let unauthorized = await router.respond(
      to: HTTPRequest(method: "POST", path: "/v1/screen/frame", body: try frameBody()))
    #expect(unauthorized.status == 401)
    #expect(try unauthorized.errorCode == .unauthorized)

    let response = await router.respond(
      to: request("POST", "/v1/screen/frame", body: try frameBody(.mainActor)))
    #expect(response.status == 200)
    #expect(response.headers["Content-Type"] == "image/jpeg")
    #expect(response.body == Self.frame().jpeg)
    let frame = try ScreenFrame(body: response.body, header: { response.headers[$0] })
    #expect(frame.capture == .mainActor)
  }

  @Test func rawCommandFailuresUseTheEnvelope() async throws {
    let router = DriverRouter(token: token)
    router.handle(.screenFrame) { _ throws(DriverError) in
      throw DriverError(code: .unsupported, message: "no screenshot")
    }

    let failure = await router.respond(
      to: request("POST", "/v1/screen/frame", body: try frameBody()))
    #expect(failure.status == 200)
    #expect(failure.headers["Content-Type"] == "application/json")
    #expect(try failure.errorCode == .unsupported)

    let wire =
      #"{"commandId":"00000000-0000-0000-0000-000000000001","payload":"#
      + #"{"capture":"offMain","quality":0.6,"scale":2}}"#
    let invalid = await router.respond(
      to: request("POST", "/v1/screen/frame", body: Data(wire.utf8)))
    #expect(invalid.status == 400)
    #expect(try invalid.errorCode == .invalidArguments)
  }

  @Test func rawCommandsAnswerWhileACommandHoldsTheMainActor() async throws {
    let router = DriverRouter(token: token)
    let frameServed = Flag()
    router.handle(.act) { _ in
      // Blocks the main actor, as a synchronous XCTest call does.
      let deadline = ContinuousClock.now + .seconds(2)
      while !frameServed.isSet, ContinuousClock.now < deadline {}
      return Self.tapped
    }
    router.handle(.screenFrame) { _ in
      frameServed.set()
      return Self.frame()
    }

    let actRequest = try act(appId: "app")
    let frameRequest = request("POST", "/v1/screen/frame", body: try frameBody())
    async let act = router.respond(to: actRequest)
    async let frame = Task.detached {
      try? await Task.sleep(for: .milliseconds(50))
      return await router.respond(to: frameRequest)
    }.value
    let (frameResponse, _) = await (frame, act)
    #expect(frameResponse.status == 200)
    #expect(frameServed.isSet, "the frame didn't wait for the act")
  }

  @Test func whenIdleWaitsOutRunningCommandsButNotRawOnes() async throws {
    let router = DriverRouter(token: token)
    var log: [String] = []
    router.handle(.act) { _ in
      log.append("act started")
      try? await Task.sleep(for: .milliseconds(100))
      log.append("act finished")
      return Self.tapped
    }
    router.handle(.screenFrame) { _ in Self.frame() }
    #expect(!router.isRunningCommand)
    #expect(await router.whenIdle { 1 } == 1, "at once when idle")

    _ = await router.respond(to: request("POST", "/v1/screen/frame", body: try frameBody()))
    #expect(!router.isRunningCommand, "a raw command doesn't count")
    let request = try act(appId: "app")
    async let act = router.respond(to: request)
    try await Task.sleep(for: .milliseconds(20))
    #expect(router.isRunningCommand)
    await router.whenIdle { log.append("idle") }
    _ = await act
    #expect(log == ["act started", "act finished", "idle"])
    #expect(!router.isRunningCommand)
  }

  // MARK: - Helpers

  nonisolated static func frame(capture: FramePayload.Capture = .offMain) -> ScreenFrame {
    ScreenFrame(
      jpeg: Data([0xFF, 0xD8, 0xFF, 0xD9]), width: 2, height: 4, capture: capture,
      capturedAt: Date(timeIntervalSince1970: 1_792_000_000), captureMs: 100)
  }

  func frameBody(_ capture: FramePayload.Capture = .offMain) throws -> Data {
    try JSONEncoder.driver.encode(DriverRequest(payload: FramePayload(capture: capture)))
  }

  static let health = HealthInfo(
    driverVersion: "test", platform: .ios, osVersion: "27.0", deviceName: "Test", uptimeMs: 0,
    supportedCommands: ["/v1/health"])
  static let tapped = ActResult(method: .element, resolvedFrame: nil, matches: 1, durationMs: 1)

  func request(_ method: String, _ path: String, body: Data = Data()) -> HTTPRequest {
    HTTPRequest(
      method: method, path: path, headers: ["authorization": "Bearer \(token)"], body: body)
  }

  func act(appId: String, commandId: UUID = UUID()) throws -> HTTPRequest {
    let payload = ActPayload(
      appId: appId, target: .element(query: .identifier("id"), expectedFrame: nil),
      action: .tap)
    let body = try JSONEncoder.driver.encode(
      DriverRequest(commandId: commandId, payload: payload))
    return request("POST", "/v1/act", body: body)
  }
}

/// Set once, read from any thread.
private final class Flag: Sendable {
  private let value = Mutex(false)

  var isSet: Bool { value.withLock { $0 } }

  func set() { value.withLock { $0 = true } }
}

extension HTTPResponse {
  fileprivate func envelope<Result>(_: Result.Type) throws -> DriverResponse<Result> {
    try JSONDecoder.driver.decode(DriverResponse<Result>.self, from: body)
  }

  fileprivate var errorCode: DriverError.Code? {
    get throws { try envelope(EmptyPayload.self).error?.code }
  }
}
