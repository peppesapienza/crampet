import CrampetDriverCore
import Foundation
import Synchronization
import Testing

@MainActor
struct DriverRouterTests {
  let token = "secret"

  @Test func aMissingOrWrongTokenIsUnauthorized() async throws {
    // Given a router with a health handler
    let router = DriverRouter(token: token)
    router.handle(.health) { _ in Self.health }

    for headers in [[:], ["authorization": "Bearer wrong"]] {
      // When a request has no token, or a wrong one
      let response = await router.respond(
        to: HTTPRequest(method: "GET", path: "/v1/health", headers: headers))

      // Then it answers 401 unauthorized
      #expect(response.status == 401)
      #expect(try response.errorCode == .unauthorized)
    }
  }

  @Test(arguments: ["/v1/nope", "/v1/health"])
  func aPathWithNoRegisteredCommandIsUnknownCommand(path: String) async throws {
    // When a path with no registered command is requested
    let response = await DriverRouter(token: token).respond(to: request("GET", path))

    // Then it answers 404 unknown command
    #expect(response.status == 404)
    #expect(try response.errorCode == .unknownCommand)
  }

  @Test func aMalformedBodyIsInvalidArguments() async throws {
    // Given a router with an act handler
    let router = DriverRouter(token: token)
    router.handle(.act) { _ in Self.tapped }

    // When the body is malformed
    let response = await router.respond(to: request("POST", "/v1/act", body: Data("{".utf8)))

    // Then it answers 400 invalid arguments
    #expect(response.status == 400)
    #expect(try response.errorCode == .invalidArguments)
  }

  @Test func aQueryWithoutAnIdentityKeyIsInvalidArgumentsAndNeverReachesTheHandler()
    async throws
  {
    // Given a router whose act handler counts its calls
    let router = DriverRouter(token: token)
    var calls = 0
    router.handle(.act) { _ in
      calls += 1
      return Self.tapped
    }
    let body =
      #"{"payload":{"action":{"tap":{}},"#
      + #""allowCoordinateFallback":true,"appId":"app","maxFrameDrift":24,"#
      + #""target":{"element":{"query":{"index":0}}},"timeoutMs":3000}}"#

    // When an act query has no identity key
    let response = await router.respond(to: request("POST", "/v1/act", body: Data(body.utf8)))

    // Then it answers 400 invalid arguments, and the handler never runs
    #expect(response.status == 400)
    let error = try response.envelope(EmptyPayload.self).error
    #expect(error?.code == .invalidArguments)
    #expect(error?.message.contains("ElementQuery needs identifier, label or text") == true)
    #expect(calls == 0)
  }

  @Test func anEmptyBodyIsAcceptedForAnEmptyPayloadCommand() async throws {
    // Given a router with a health handler
    let router = DriverRouter(token: token)
    router.handle(.health) { _ in Self.health }

    // When an empty body is sent to health
    let response = await router.respond(to: request("GET", "/v1/health"))

    // Then it answers 200 with the health info
    #expect(response.status == 200)
    let decoded = try response.envelope(HealthInfo.self)
    #expect(decoded.ok)
    #expect(decoded.data?.driverVersion == "test")
  }

  @Test func supportedCommandsListTheRegisteredPathsSortedAndUnique() {
    // Given a router with no commands
    let router = DriverRouter(token: token)
    #expect(router.supportedCommands.isEmpty)

    // When commands are registered, some of them twice
    router.handle(.shutdown) { _ in EmptyPayload() }
    router.handle(.act) { _ in Self.tapped }
    router.handle(.health) { _ in Self.health }
    router.handle(.act) { _ in Self.tapped }

    // Then the paths are listed sorted and without repeats
    #expect(router.supportedCommands == ["/v1/act", "/v1/health", "/v1/shutdown"])
  }

  @Test func aHandlerSuccessAndFailureBothUseTheEnvelope() async throws {
    // Given an act handler that fails for one app id
    let router = DriverRouter(token: token)
    router.handle(.act) { payload throws(DriverError) in
      guard payload.appId == "ok" else {
        throw DriverError(code: .targetNotFound, message: "nothing there")
      }
      return Self.tapped
    }

    // When it is called with a good app id and a bad one
    let success = await router.respond(to: try act(appId: "ok"))
    let failure = await router.respond(to: try act(appId: "missing"))

    // Then both responses use the envelope
    #expect(success.status == 200)
    let result = try success.envelope(ActResult.self)
    #expect(result.ok && result.error == nil)
    #expect(result.data?.method == .element)
    #expect(failure.status == 200)
    let error = try failure.envelope(ActResult.self)
    #expect(!error.ok && error.data == nil)
    #expect(error.error?.code == .targetNotFound)
    #expect(error.error?.message == "nothing there")
  }

  @Test func aRawCommandAnswersItsBytesWithHeadersAndNeedsTheToken() async throws {
    // Given a raw screen-frame handler
    let router = DriverRouter(token: token)
    router.handle(.screenFrame) { payload in
      Self.frame(capture: payload.capture)
    }

    // When a request has no token
    let unauthorized = await router.respond(
      to: HTTPRequest(method: "POST", path: "/v1/screen/frame", body: try frameBody()))
    let response = await router.respond(
      to: request("POST", "/v1/screen/frame", body: try frameBody(.mainActor)))

    // Then it answers 401
    #expect(unauthorized.status == 401)
    #expect(try unauthorized.errorCode == .unauthorized)
    #expect(response.status == 200)
    #expect(response.headers["Content-Type"] == "image/jpeg")
    #expect(response.body == Self.frame().jpeg)
    let frame = try ScreenFrame(body: response.body, header: { response.headers[$0] })
    #expect(frame.capture == .mainActor)
  }

  @Test func aRawCommandFailureAndABadBodyUseTheEnvelope() async throws {
    // Given a raw handler that fails
    let router = DriverRouter(token: token)
    router.handle(.screenFrame) { _ throws(DriverError) in
      throw DriverError(code: .unsupported, message: "no screenshot")
    }
    let wire = #"{"payload":{"capture":"offMain","quality":0.6,"scale":2}}"#

    // When the handler fails, and a body has a bad value
    let failure = await router.respond(
      to: request("POST", "/v1/screen/frame", body: try frameBody()))
    let invalid = await router.respond(
      to: request("POST", "/v1/screen/frame", body: Data(wire.utf8)))

    // Then the failure uses the envelope, and the bad body is 400 invalid arguments
    #expect(failure.status == 200)
    #expect(failure.headers["Content-Type"] == "application/json")
    #expect(try failure.errorCode == .unsupported)
    #expect(invalid.status == 400)
    #expect(try invalid.errorCode == .invalidArguments)
  }

  @Test func aRawCommandAnswersWhileACommandHoldsTheMainActor() async throws {
    // Given an act that blocks the main actor until the frame is served, as a synchronous XCTest call does
    let router = DriverRouter(token: token)
    let frameServed = Flag()
    router.handle(.act) { _ in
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

    // When the act and the frame are sent together
    async let act = router.respond(to: actRequest)
    async let frame = Task.detached {
      try? await Task.sleep(for: .milliseconds(50))
      return await router.respond(to: frameRequest)
    }.value
    let (frameResponse, _) = await (frame, act)

    // Then the frame is served during the act, not after it
    #expect(frameResponse.status == 200)
    #expect(frameServed.isSet, "the frame didn't wait for the act")
  }

  @Test func whenIdleWaitsOutRunningCommandsButNotRawOnes() async throws {
    // Given an act that takes 100 ms, and a log of its start and end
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

    // When a raw command runs, then an act is in flight
    _ = await router.respond(to: request("POST", "/v1/screen/frame", body: try frameBody()))
    #expect(!router.isRunningCommand, "a raw command doesn't count")
    let request = try act(appId: "app")
    async let act = router.respond(to: request)
    try await Task.sleep(for: .milliseconds(20))
    #expect(router.isRunningCommand)
    await router.whenIdle { log.append("idle") }
    _ = await act

    // Then whenIdle waits for the act, and a raw command doesn't count as running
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

  func act(appId: String) throws -> HTTPRequest {
    let payload = ActPayload(
      appId: appId, target: .element(query: .identifier("id"), expectedFrame: nil),
      action: .tap)
    let body = try JSONEncoder.driver.encode(DriverRequest(payload: payload))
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
