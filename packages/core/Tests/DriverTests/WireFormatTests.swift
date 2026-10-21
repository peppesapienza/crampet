import CrampetDriver
import CrampetPrimitives
import Foundation
import Testing

struct WireFormatTests {
  private func roundTrip<T: Codable & Equatable>(_ value: T) throws -> T {
    try JSONDecoder.driver.decode(T.self, from: JSONEncoder.driver.encode(value))
  }

  @Test func actPayloadMatchesDocumentedShape() throws {
    let payload = ActPayload(
      appId: "dev.crampet.fixtures.sampleapp",
      target: .element(
        query: .identifier("suc.generate").type(.button),
        expectedFrame: Rect(x: 24, y: 612, width: 342, height: 50)
      ),
      action: .tap
    )
    #expect(
      try wireJSON(payload)
        == #"{"action":{"tap":{}},"allowCoordinateFallback":true,"#
        + #""appId":"dev.crampet.fixtures.sampleapp","maxFrameDrift":24,"#
        + #""target":{"element":{"expectedFrame":{"height":50,"width":342,"x":24,"y":612},"#
        + #""query":{"elementType":"button","identifier":"suc.generate"}}},"timeoutMs":3000}"#
    )
  }

  @Test func pointTargetAndActionsWithArguments() throws {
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
  func actionsRoundTrip(action: ActPayload.Action) throws {
    #expect(try roundTrip(action) == action)
  }

  @Test func requestEnvelopeCarriesCommandId() throws {
    let id = UUID(uuidString: "00000000-0000-0000-0000-000000000001")!
    let request = DriverRequest(
      commandId: id, payload: AppPayload(appId: "dev.crampet.fixtures.sampleapp"))
    #expect(
      try wireJSON(request)
        == #"{"commandId":"00000000-0000-0000-0000-000000000001","#
        + #""payload":{"appId":"dev.crampet.fixtures.sampleapp"}}"#
    )
    #expect(try roundTrip(request) == request)
  }

  @Test func responseEnvelope() throws {
    let success = DriverResponse<AppStatus>.success(AppStatus(appId: "x", state: .foreground))
    #expect(try wireJSON(success) == #"{"data":{"appId":"x","state":"foreground"},"ok":true}"#)
    #expect(try success.get().state == .foreground)

    let failure = DriverResponse<AppStatus>.failure(
      DriverError(code: .targetNotFound, message: "No element matches")
    )
    #expect(
      try wireJSON(failure)
        == #"{"error":{"code":"TARGET_NOT_FOUND","message":"No element matches"},"ok":false}"#
    )
    #expect(throws: DriverError(code: .targetNotFound, message: "No element matches")) {
      try failure.get()
    }
  }

  @Test func snapshotRoundTrips() throws {
    let snapshot = RawSnapshot(
      app: RawSnapshot.Node(
        elementType: .application, label: "SampleApp",
        frame: Rect(x: 0, y: 0, width: 402, height: 874),
        children: [
          RawSnapshot.Node(
            elementType: .secureTextField, identifier: "signIn.password",
            placeholder: "Password", frame: Rect(x: 16, y: 300, width: 370, height: 44),
            hasFocus: true
          )
        ]
      ),
      system: [],
      screen: Size(width: 402, height: 874),
      orientation: .portrait,
      durationMs: 120
    )
    #expect(try roundTrip(snapshot) == snapshot)
  }

  @Test func elementTypeIsAnOpenPlainString() throws {
    #expect(try wireJSON(ElementType.button) == #""button""#)
    #expect(
      try wireJSON(ElementQuery.label("Wi-Fi").type(.switch))
        == #"{"elementType":"switch","label":"Wi-Fi"}"#)

    let wire =
      #"{"children":[],"elementType":"android.widget.Button","frame":"#
      + #"{"height":48,"width":120,"x":0,"y":0},"hasFocus":false,"isEnabled":true,"#
      + #""isSelected":false,"label":"Pay"}"#
    let node = try decodeWire(RawSnapshot.Node.self, from: wire)
    #expect(node.elementType == "android.widget.Button")
    #expect(node.elementType != .button)
    #expect(try wireJSON(node) == wire)
    #expect(try roundTrip(node) == node)
  }

  @Test func commandPathsAreVersionedAndUnique() {
    let paths = DriverCommands.all.map { $0.path }
    #expect(DriverCommands.all.count == 11)
    #expect(paths.allSatisfy { $0.hasPrefix("/v1/") })
    #expect(Set(paths).count == paths.count)
    for command in DriverCommands.all {
      #expect(command.method == (command == HealthCommand.self ? .get : .post), "\(command.path)")
    }
  }

  private func describe<C: DriverCommand>(_ command: C) -> (HTTPMethod, String) {
    (C.method, C.path)
  }

  private func resultType<C: DriverCommand>(_: C) -> C.Result.Type { C.Result.self }

  private func payloadType<C: DriverCommand>(_: C) -> C.Payload.Type { C.Payload.self }

  @Test func staticMembersInferCommandTypes() {
    #expect(describe(.act) == (.post, "/v1/act"))
    #expect(describe(.health) == (.get, "/v1/health"))
    #expect(resultType(.snapshot) == RawSnapshot.self)
    #expect(payloadType(.snapshot) == SnapshotPayload.self)
    #expect(payloadType(.hideKeyboard) == AppPayload.self)
    #expect(payloadType(.shutdown) == EmptyPayload.self)
    #expect(resultType(.swipe) == EmptyPayload.self)

    let command: any DriverCommand<ActPayload, ActResult> = .act
    #expect(type(of: command).path == "/v1/act")
  }
}
