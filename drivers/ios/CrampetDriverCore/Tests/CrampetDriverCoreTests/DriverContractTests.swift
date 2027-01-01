import CrampetDriverCore
import Foundation
import Testing

/// The `/v1` contract in `contracts/driver/`, shared with `crampet-driver-api`'s tests and, later,
/// the Android driver's (13 §8). Each file is the exact bytes `JSONEncoder.driver` puts on the
/// wire. `CRAMPET_WRITE_CONTRACTS=1 swift test --filter DriverContractTests` rewrites them.
struct DriverContractTests {
  static let directory = URL(filePath: #filePath)
    .deletingLastPathComponent().deletingLastPathComponent().deletingLastPathComponent()
    .deletingLastPathComponent().deletingLastPathComponent().deletingLastPathComponent()
    .appending(path: "contracts/driver")

  @Test func everyFileIsWhatTheTypesEncode() throws {
    // Given the contract files, rewritten from the types when the env var asks for it
    if ProcessInfo.processInfo.environment["CRAMPET_WRITE_CONTRACTS"] == "1" { try Self.write() }
    // When / Then each file is what the types encode
    for file in Self.files {
      let bytes = try Data(contentsOf: Self.directory.appending(path: file.path))
      #expect(
        String(decoding: try file.encode(), as: UTF8.self)
          == String(decoding: bytes, as: UTF8.self), "\(file.path)")
    }
  }

  @Test func everyFileDecodesAndReencodesToTheSameBytes() throws {
    // When / Then each file decodes and re-encodes to the same bytes
    for file in Self.files {
      let bytes = try Data(contentsOf: Self.directory.appending(path: file.path))
      #expect(
        String(decoding: try file.roundTrip(bytes), as: UTF8.self)
          == String(decoding: bytes, as: UTF8.self), "\(file.path)")
    }
  }

  @Test func everyInvalidRequestFailsDecoding() throws {
    // When / Then each invalid request fails to decode
    for file in Self.invalid {
      let bytes = try Data(contentsOf: Self.directory.appending(path: file.path))
      #expect(throws: DecodingError.self, "\(file.path)") { try file.decode(bytes) }
    }
  }

  /// A file nobody checks would drift unnoticed.
  @Test func everyFileInTheDirectoryIsChecked() throws {
    // Given the JSON files in the contract directory, and the ones the tests list
    let listed = Set(Self.files.map(\.path) + Self.invalid.map(\.path))
    let enumerator = FileManager.default.enumerator(
      at: Self.directory, includingPropertiesForKeys: [.isRegularFileKey])
    var found: Set<String> = []

    // When the directory is enumerated
    while let url = enumerator?.nextObject() as? URL {
      guard try url.resourceValues(forKeys: [.isRegularFileKey]).isRegularFile == true,
        url.pathExtension == "json"
      else { continue }
      found.insert(String(url.path.dropFirst(Self.directory.path.count + 1)))
    }

    // Then it holds exactly the files the tests check
    #expect(found == listed)
  }

  // MARK: - The files

  struct File {
    let path: String
    let encode: @Sendable () throws -> Data
    let roundTrip: @Sendable (Data) throws -> Data
  }

  struct Invalid {
    let path: String
    let text: String
    let decode: @Sendable (Data) throws -> Void
  }

  static func file<T: Codable & Sendable>(_ path: String, _ value: T) -> File {
    File(
      path: path, encode: { try JSONEncoder.driver.encode(value) },
      roundTrip: { try JSONEncoder.driver.encode(JSONDecoder.driver.decode(T.self, from: $0)) })
  }

  static func request<P: Codable & Sendable>(_ command: String, _ name: String, _ payload: P)
    -> File
  {
    file("commands/\(command)/\(name).json", DriverRequest(payload: payload))
  }

  static func response<R: Codable & Sendable>(_ command: String, _ name: String, _ data: R) -> File
  {
    file("commands/\(command)/\(name).json", DriverResponse<R>.success(data))
  }

  static func invalid<P: Codable & Sendable>(_ name: String, _: P.Type, _ text: String) -> Invalid {
    Invalid(
      path: "invalid/\(name).json", text: text,
      decode: { _ = try JSONDecoder.driver.decode(DriverRequest<P>.self, from: $0) })
  }

  static let appId = "dev.crampet.fixtures.sampleapp"
  static let empty = EmptyPayload()

  static var files: [File] {
    commands
      + DriverError.Code.allCases.map { code in
        file("errors/\(code.rawValue).json", DriverResponse<EmptyPayload>.failure(error(code)))
      }
  }

  static func error(_ code: DriverError.Code) -> DriverError {
    switch code {
    case .targetNotFound:
      DriverError(
        code: code, message: #"No element matches identifier="suc.generate""#,
        hint: "Take a new snapshot")
    case .targetAmbiguous:
      DriverError(code: code, message: #"2 elements match label="Pay""#, hint: "Add an index")
    case .targetMoved:
      DriverError(code: code, message: "The element moved 31.5 pt from its expected frame")
    case .targetNotHittable:
      DriverError(code: code, message: #"Covered by staticText "Copied!""#)
    case .invalidArguments:
      DriverError(
        code: code, message: "Bad request body: ElementQuery needs identifier, label or text")
    case .unknownCommand:
      DriverError(code: code, message: "POST /v1/teleport isn't a command of this driver")
    default:
      DriverError(code: code, message: "\(code.rawValue) from the contract")
    }
  }

  static var commands: [File] {
    let health = HealthInfo(
      driverVersion: "0.0.1", platform: .ios, osVersion: "27.0", deviceName: "iPhone 17",
      uptimeMs: 12_034, supportedCommands: DriverCommands.all.map { $0.path }.sorted())
    let button = Rect(x: 24, y: 612, width: 342, height: 50)
    let alert = AlertResult.Alert(
      title: "Allow “SampleApp” to use your location?",
      message: "Shows nearby stores.\nYou can change this in Settings.",
      buttons: ["Allow Once", "Allow While Using App", "Don’t Allow"])
    let frame = ScreenFrame(
      jpeg: Data([0xFF, 0xD8, 0xFF]), width: 603, height: 1311, capture: .offMain,
      capturedAt: Date(timeIntervalSince1970: 1_792_000_000.123), captureMs: 104)
    let mainActorFrame = ScreenFrame(
      jpeg: Data([0xFF, 0xD8, 0xFF]), width: 1206, height: 2622, capture: .mainActor,
      capturedAt: Date(timeIntervalSince1970: 1_792_000_001), captureMs: 96)
    return [
      request("health", "request", empty),
      response("health", "response", health),

      request("activate", "request", AppPayload(appId: appId)),
      response("activate", "response", AppStatus(appId: appId, state: .foreground)),
      request("appState", "request", AppPayload(appId: appId)),
      response("appState", "response", AppStatus(appId: appId, state: .background)),
      response("appState", "response.not-running", AppStatus(appId: appId, state: .notRunning)),
      response("appState", "response.unknown", AppStatus(appId: appId, state: .unknown)),

      request("snapshot", "request", SnapshotPayload(appId: appId)),
      request(
        "snapshot", "request.max-depth",
        SnapshotPayload(appId: appId, maxDepth: 12, includeSystemSurfaces: false)),
      response("snapshot", "response", snapshot),
      response("snapshot", "response.unknown-element-type", unknownElementTypes),
      response("snapshot", "response.upside-down", minimalSnapshot(.portraitUpsideDown)),
      response("snapshot", "response.landscape-right", minimalSnapshot(.landscapeRight)),

      request(
        "act", "request",
        ActPayload(
          appId: appId,
          target: .element(
            query: .identifier("suc.generate").type(.button), expectedFrame: button),
          action: .tap)),
      request(
        "act", "request.double-tap",
        ActPayload(
          appId: appId, target: .element(query: .label("Pay").type(.button), expectedFrame: nil),
          action: .doubleTap, timeoutMs: 5000, maxFrameDrift: 12.5,
          allowCoordinateFallback: false)),
      request(
        "act", "request.long-press-point",
        ActPayload(
          appId: appId, target: .point(x: 201, y: 437.5), action: .longPress(durationMs: 800))),
      request(
        "act", "request.type-text",
        ActPayload(
          appId: appId,
          target: .element(
            query: .identifier("signIn.email").type(.textField),
            expectedFrame: Rect(x: 16, y: 244.33333333333334, width: 370, height: 44)),
          action: .typeText(text: "a@b.c / “ü” \\ \"q\"\t", replace: true))),
      request(
        "act", "request.clear",
        ActPayload(
          appId: appId, target: .element(query: .text("Total").index(2), expectedFrame: nil),
          action: .clear)),
      request(
        "act", "request.scroll-into-view",
        ActPayload(
          appId: appId,
          target: .element(
            query: .identifier("row").label("Single-use card").index(1), expectedFrame: nil),
          action: .scrollIntoView)),
      response(
        "act", "response",
        ActResult(method: .element, resolvedFrame: button, matches: 1, durationMs: 412)),
      response(
        "act", "response.coordinate-fallback",
        ActResult(
          method: .coordinateAtResolvedFrame,
          resolvedFrame: Rect(x: 24.5, y: 611.6666666666666, width: 342, height: 50), matches: 1,
          durationMs: 1290)),
      response(
        "act", "response.point",
        ActResult(method: .point, resolvedFrame: nil, matches: 0, durationMs: 88)),

      request(
        "swipe", "request",
        SwipePayload(from: Point(x: 201, y: 700), to: Point(x: 201, y: 200.5), durationMs: 500)),
      response("swipe", "response", empty),

      request("alert", "request", AlertPayload(action: .get)),
      request("alert", "request.accept", AlertPayload(action: .accept, appId: appId)),
      request("alert", "request.dismiss", AlertPayload(action: .dismiss, timeoutMs: 500)),
      request(
        "alert", "request.tap-button",
        AlertPayload(action: .tapButton(label: "Allow While Using App"), appId: appId)),
      response("alert", "response", AlertResult(alert: alert)),
      response("alert", "response.none", AlertResult(alert: nil)),
      response(
        "alert", "response.untitled",
        AlertResult(alert: .init(title: nil, message: nil, buttons: ["OK"]))),

      request("pressButton", "request", ButtonPayload(button: .home)),
      request("pressButton", "request.back", ButtonPayload(button: .back)),
      request("pressButton", "request.volume-up", ButtonPayload(button: .volumeUp)),
      request("pressButton", "request.volume-down", ButtonPayload(button: .volumeDown)),
      response("pressButton", "response", empty),

      request("screenshot", "request", empty),
      response(
        "screenshot", "response",
        ScreenshotResult(png: Data([0x89, 0x50, 0x4E, 0x47, 0x0D, 0x0A, 0x1A, 0x0A, 0x00]))),

      request("screenFrame", "request", FramePayload()),
      request(
        "screenFrame", "request.main-actor",
        FramePayload(scale: 1, quality: 0.8, capture: .mainActor)),
      frameHeaders("response.headers", frame),
      frameHeaders("response.headers.main-actor", mainActorFrame),

      request("hideKeyboard", "request", AppPayload(appId: appId)),
      response("hideKeyboard", "response", empty),

      request("shutdown", "request", empty),
      response("shutdown", "response", empty),
    ]
  }

  /// A raw answer's metadata, as a JSON object of its headers: the body is the JPEG itself.
  static func frameHeaders(_ name: String, _ frame: ScreenFrame) -> File {
    File(
      path: "commands/screenFrame/\(name).json",
      encode: { try JSONEncoder.driver.encode(frame.headers) },
      roundTrip: { bytes in
        let headers = try JSONDecoder.driver.decode([String: String].self, from: bytes)
        let read = try ScreenFrame(body: Data([0xFF, 0xD8, 0xFF]), header: { headers[$0] })
        return try JSONEncoder.driver.encode(read.headers)
      })
  }

  static var snapshot: RawSnapshot {
    RawSnapshot(
      app: .init(
        elementType: .application, label: "SampleApp",
        frame: Rect(x: 0, y: 0, width: 402, height: 874),
        children: [
          .init(
            elementType: .navigationBar, identifier: "Sign in",
            frame: Rect(x: 0, y: 62, width: 402, height: 54),
            children: [
              .init(
                elementType: .staticText, label: "Sign in",
                frame: Rect(
                  x: 152.66666666666666, y: 76.33333333333333, width: 96.66666666666667,
                  height: 20.333333333333332))
            ]),
          .init(
            elementType: .textField, identifier: "signIn.email", value: "a@b.c",
            placeholder: "Email", frame: Rect(x: 16, y: 244.33333333333334, width: 370, height: 44)),
          .init(
            elementType: .secureTextField, identifier: "signIn.password",
            placeholder: "Password", frame: Rect(x: 16, y: 300, width: 370, height: 44),
            hasFocus: true),
          .init(
            elementType: .switch, identifier: "signIn.remember", label: "Remember me",
            value: "1", frame: Rect(x: 16, y: 360, width: 370, height: 31), isSelected: true),
          .init(
            elementType: .button, identifier: "signIn.submit", label: "Sign in", title: "Sign in",
            frame: Rect(x: 24, y: 612, width: 342, height: 50), isEnabled: false),
          .init(
            elementType: .staticText,
            label: "Café — “quoted” / back\\slash\ttab\nnew line\u{1}\u{7F}\u{2028}",
            frame: Rect(x: 16, y: 680, width: 370, height: -0.5)),
        ]),
      system: [
        .init(
          elementType: .keyboard, frame: Rect(x: 0, y: 538, width: 402, height: 336),
          children: [
            .init(
              elementType: .key, identifier: "a", label: "a",
              frame: Rect(x: 3, y: 548, width: 36, height: 45))
          ])
      ],
      screen: Size(width: 402, height: 874),
      orientation: .portrait,
      durationMs: 120)
  }

  /// Values this build has no constant for still decode, and re-encode unchanged.
  static var unknownElementTypes: RawSnapshot {
    RawSnapshot(
      app: .init(
        elementType: "android.widget.FrameLayout", frame: Rect(x: 0, y: 0, width: 874, height: 402),
        children: [
          .init(
            elementType: "android.widget.Button", identifier: "pay", label: "Pay",
            frame: Rect(x: 0, y: 0, width: 120, height: 48)),
          .init(
            elementType: "aFutureXcodeType", label: "New",
            frame: Rect(x: 0, y: 48, width: 120, height: 48)),
        ]),
      system: [], screen: Size(width: 874, height: 402), orientation: .landscapeLeft, durationMs: 31
    )
  }

  static func minimalSnapshot(_ orientation: RawSnapshot.Orientation) -> RawSnapshot {
    RawSnapshot(
      app: .init(elementType: .application, frame: Rect(x: 0, y: 0, width: 402, height: 874)),
      system: [], screen: Size(width: 402, height: 874), orientation: orientation, durationMs: 9)
  }

  /// Bodies the driver answers `INVALID_ARGS` for (`errors/INVALID_ARGS.json`): hand-written, since
  /// the types can't encode them.
  static var invalid: [Invalid] {
    [
      invalid(
        "act-query-without-identity-key", ActPayload.self,
        #"{"payload":{"action":{"tap":{}},"allowCoordinateFallback":true,"appId":"dev.crampet.fixtures.sampleapp","maxFrameDrift":24,"target":{"element":{"query":{"elementType":"button","index":0}}},"timeoutMs":3000}}"#
      ),
      invalid(
        "act-missing-timeout", ActPayload.self,
        #"{"payload":{"action":{"tap":{}},"allowCoordinateFallback":true,"appId":"dev.crampet.fixtures.sampleapp","maxFrameDrift":24,"target":{"point":{"x":1,"y":2}}}}"#
      ),
      invalid(
        "act-unknown-action", ActPayload.self,
        #"{"payload":{"action":{"pinch":{}},"allowCoordinateFallback":true,"appId":"dev.crampet.fixtures.sampleapp","maxFrameDrift":24,"target":{"point":{"x":1,"y":2}},"timeoutMs":3000}}"#
      ),
      invalid(
        "frame-scale-out-of-range", FramePayload.self,
        #"{"payload":{"capture":"offMain","quality":0.6,"scale":1.5}}"#),
      invalid(
        "frame-quality-out-of-range", FramePayload.self,
        #"{"payload":{"capture":"offMain","quality":-0.1,"scale":0.5}}"#),
      invalid(
        "frame-unknown-capture", FramePayload.self,
        #"{"payload":{"capture":"elsewhere","quality":0.6,"scale":0.5}}"#),
      invalid("unknown-button", ButtonPayload.self, #"{"payload":{"button":"power"}}"#),
      invalid("missing-payload", AppPayload.self, #"{"appId":"dev.crampet.fixtures.sampleapp"}"#),
    ]
  }

  static func write() throws {
    for file in files {
      let url = directory.appending(path: file.path)
      try FileManager.default.createDirectory(
        at: url.deletingLastPathComponent(), withIntermediateDirectories: true)
      try file.encode().write(to: url)
    }
    for file in invalid {
      let url = directory.appending(path: file.path)
      try FileManager.default.createDirectory(
        at: url.deletingLastPathComponent(), withIntermediateDirectories: true)
      try Data(file.text.utf8).write(to: url)
    }
  }
}
