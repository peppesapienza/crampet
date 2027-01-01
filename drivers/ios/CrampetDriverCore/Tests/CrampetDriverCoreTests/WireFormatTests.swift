import CrampetDriverCore
import Foundation
import Testing

struct WireFormatTests {
  private func roundTrip<T: Codable & Equatable>(_ value: T) throws -> T {
    try JSONDecoder.driver.decode(T.self, from: JSONEncoder.driver.encode(value))
  }

  @Test func anActPayloadIsWrittenInTheDocumentedShape() throws {
    // Given an act payload for a tap on an element with a frame
    let payload = ActPayload(
      appId: "dev.crampet.fixtures.sampleapp",
      target: .element(
        query: .identifier("suc.generate").type(.button),
        expectedFrame: Rect(x: 24, y: 612, width: 342, height: 50)
      ),
      action: .tap
    )

    // When / Then it is written in the documented shape
    #expect(
      try wireJSON(payload)
        == #"{"action":{"tap":{}},"allowCoordinateFallback":true,"#
        + #""appId":"dev.crampet.fixtures.sampleapp","maxFrameDrift":24,"#
        + #""target":{"element":{"expectedFrame":{"height":50,"width":342,"x":24,"y":612},"#
        + #""query":{"elementType":"button","identifier":"suc.generate"}}},"timeoutMs":3000}"#
    )
  }

  @Test func aPointTargetAndActionsWithArgumentsAreWrittenAsTheContractHasThem()
    throws
  {
    // When / Then points and actions with arguments are written as the contract has them
    #expect(try wireJSON(ActPayload.Target.point(x: 10, y: 20)) == #"{"point":{"x":10,"y":20}}"#)
    #expect(
      try wireJSON(ActPayload.Action.typeText(text: "a@b.c", replace: true))
        == #"{"typeText":{"replace":true,"text":"a@b.c"}}"#
    )
    #expect(
      try wireJSON(ActPayload.Action.longPress(durationMs: 800))
        == #"{"longPress":{"durationMs":800}}"#
    )
  }

  @Test(arguments: [
    ActPayload.Action.tap, .doubleTap, .longPress(durationMs: 500),
    .typeText(text: "hi", replace: false), .clear, .scrollIntoView,
  ])
  func anActionRoundTrips(action: ActPayload.Action) throws {
    // When / Then each action round-trips
    #expect(try roundTrip(action) == action)
  }

  @Test func aRequestCarriesItsPayloadInAnEnvelope() throws {
    // Given a request with an app id
    let request = DriverRequest(payload: AppPayload(appId: "dev.crampet.fixtures.sampleapp"))

    // When / Then it is written in an envelope and round-trips
    #expect(try wireJSON(request) == #"{"payload":{"appId":"dev.crampet.fixtures.sampleapp"}}"#)
    #expect(try roundTrip(request) == request)
  }

  @Test func aResponseIsASuccessOrAFailureEnvelope() throws {
    // Given a success and a failure response
    let success = DriverResponse<AppStatus>.success(AppStatus(appId: "x", state: .foreground))
    let failure = DriverResponse<AppStatus>.failure(
      DriverError(code: .targetNotFound, message: "No element matches")
    )

    // When / Then each is written in the envelope, and the success reads back
    #expect(try wireJSON(success) == #"{"data":{"appId":"x","state":"foreground"},"ok":true}"#)
    #expect(try success.get().state == .foreground)
    #expect(
      try wireJSON(failure)
        == #"{"error":{"code":"TARGET_NOT_FOUND","message":"No element matches"},"ok":false}"#
    )
    #expect(throws: DriverError(code: .targetNotFound, message: "No element matches")) {
      try failure.get()
    }
  }

  @Test func anElementTypeIsAnOpenPlainString() throws {
    // Given a node with an element type this build doesn't know, as JSON
    let wire =
      #"{"children":[],"elementType":"android.widget.Button","frame":"#
      + #"{"height":48,"width":120,"x":0,"y":0},"hasFocus":false,"isEnabled":true,"#
      + #""isSelected":false,"label":"Pay"}"#

    // When it is decoded
    let node = try decodeWire(RawSnapshot.Node.self, from: wire)

    // Then it re-encodes unchanged, and button is written as a plain string
    #expect(try wireJSON(ElementType.button) == #""button""#)
    #expect(
      try wireJSON(ElementQuery.label("Wi-Fi").type(.switch))
        == #"{"elementType":"switch","label":"Wi-Fi"}"#)
    #expect(node.elementType == "android.widget.Button")
    #expect(node.elementType != .button)
    #expect(try wireJSON(node) == wire)
    #expect(try roundTrip(node) == node)
  }

  @Test func everyCommandPathIsVersionedUniqueAndHasItsMethod() {
    // Given the driver's command list
    let paths = DriverCommands.all.map { $0.path }

    // When / Then the paths are versioned and unique, and each has its method
    #expect(DriverCommands.all.count == 12)
    #expect(paths.allSatisfy { $0.hasPrefix("/v1/") })
    #expect(Set(paths).count == paths.count)
    for command in DriverCommands.all {
      #expect(command.method == (command == HealthCommand.self ? .get : .post), "\(command.path)")
    }
  }

  @Test func aFramePayloadIsWrittenInTheDocumentedShape() throws {
    // Given a frame payload
    let fallback = FramePayload(scale: 1, quality: 0.8, capture: .mainActor)

    // When / Then it is written in the documented shape and round-trips
    #expect(
      try wireJSON(FramePayload()) == #"{"capture":"offMain","quality":0.6,"scale":0.5}"#)
    #expect(try roundTrip(fallback) == fallback)
  }

  @Test(arguments: [
    #"{"capture":"offMain","quality":0.6,"scale":0}"#,
    #"{"capture":"offMain","quality":0.6,"scale":1.5}"#,
    #"{"capture":"offMain","quality":-0.1,"scale":0.5}"#,
    #"{"capture":"elsewhere","quality":0.6,"scale":0.5}"#,
    #"{"quality":0.6,"scale":0.5}"#,
  ])
  func aFramePayloadOutOfRangeOrMissingAFieldFailsDecoding(wire: String) {
    // When / Then out-of-range values and missing fields fail to decode
    #expect(throws: DecodingError.self) { try decodeWire(FramePayload.self, from: wire) }
  }

  @Test func aScreenFrameTravelsInTheBodyAndTheHeaders() throws {
    // Given a screen frame
    let frame = ScreenFrame(
      jpeg: Data([0xFF, 0xD8, 0xFF]), width: 603, height: 1311, capture: .offMain,
      capturedAt: Date(timeIntervalSince1970: 1_792_000_000.123), captureMs: 104)

    // When / Then it travels in the body and the headers, and reads back
    #expect(frame.body == frame.jpeg)
    #expect(
      frame.headers == [
        "x-crampet-frame-width": "603", "x-crampet-frame-height": "1311",
        "x-crampet-frame-capture": "offMain", "x-crampet-frame-captured-at": "1792000000123",
        "x-crampet-frame-capture-ms": "104",
      ])
    #expect(try ScreenFrame(body: frame.body, header: { frame.headers[$0] }) == frame)
  }

  @Test func aScreenFrameWithoutItsHeadersOrBodyIsAProtocolMismatch() {
    // Given a frame, and headers that are wrong or missing
    let frame = ScreenFrame(
      jpeg: Data([0xFF]), width: 1, height: 1, capture: .mainActor, capturedAt: Date(),
      captureMs: 1)
    var headers = frame.headers

    // When / Then each bad header or an empty body is a protocol mismatch
    headers[ScreenFrame.Header.width] = "wide"
    #expect(throws: DriverError.self) { try ScreenFrame(body: frame.body, header: { headers[$0] }) }
    headers[ScreenFrame.Header.width] = nil
    #expect(throws: DriverError.self) { try ScreenFrame(body: frame.body, header: { headers[$0] }) }
    #expect(throws: DriverError.self) {
      try ScreenFrame(body: Data(), header: { frame.headers[$0] })
    }
  }

  private func describe<C: DriverCommand>(_ command: C) -> (HTTPMethod, String) {
    (C.method, C.path)
  }

  private func describe<C: DriverRawCommand>(_ command: C) -> (HTTPMethod, String) {
    (C.method, C.path)
  }

  private func resultType<C: DriverCommand>(_: C) -> C.Result.Type { C.Result.self }

  private func payloadType<C: DriverCommand>(_: C) -> C.Payload.Type { C.Payload.self }

  @Test func staticMembersInferTheirCommandTypes() {
    // When / Then static members infer the command's method, path, payload and result types
    #expect(describe(.act) == (.post, "/v1/act"))
    #expect(describe(.health) == (.get, "/v1/health"))
    #expect(describe(.screenFrame) == (.post, "/v1/screen/frame"))
    #expect(resultType(.snapshot) == RawSnapshot.self)
    #expect(payloadType(.snapshot) == SnapshotPayload.self)
    #expect(payloadType(.hideKeyboard) == AppPayload.self)
    #expect(payloadType(.shutdown) == EmptyPayload.self)
    #expect(resultType(.swipe) == EmptyPayload.self)

    let command: any DriverCommand<ActPayload, ActResult> = .act
    #expect(type(of: command).path == "/v1/act")
  }
}
