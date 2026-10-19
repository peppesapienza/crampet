import Foundation

/// What `/v1/screen/frame` captures. A capture costs ~100 ms whatever `scale` is (spike #134):
/// `scale` and `quality` only save encoding and bandwidth.
public struct FramePayload: Codable, Sendable, Hashable {
  /// Where the driver takes the screenshot.
  public enum Capture: String, Codable, Sendable {
    /// Off the main thread, through the Objective-C runtime: costs the commands nothing.
    case offMain
    /// The fallback, should a new Xcode break `offMain`: on the main actor, at most 2 fps and
    /// only between commands, so every frame delays the next command by up to ~100 ms.
    case mainActor
  }

  /// Of the screen's pixels.
  public let scale: Double
  public let quality: Double
  public let capture: Capture

  public init(scale: Double = 0.5, quality: Double = 0.6, capture: Capture = .offMain) {
    self.scale = scale
    self.quality = quality
    self.capture = capture
  }

  /// Refuses a `scale` or `quality` out of range, so the driver answers `INVALID_ARGS`.
  public init(from decoder: any Decoder) throws {
    let container = try decoder.container(keyedBy: CodingKeys.self)
    scale = try container.decode(Double.self, forKey: .scale)
    quality = try container.decode(Double.self, forKey: .quality)
    capture = try container.decode(Capture.self, forKey: .capture)
    guard scale > 0, scale <= 1, (0...1).contains(quality) else {
      throw DecodingError.dataCorrupted(
        DecodingError.Context(
          codingPath: decoder.codingPath,
          debugDescription: "scale must be in (0, 1] and quality in [0, 1]"))
    }
  }
}

/// One JPEG of the screen, with its size and capture time in `X-Crampet-Frame-*` headers.
public struct ScreenFrame: DriverRawBody, Hashable {
  public static let contentType = "image/jpeg"

  public let jpeg: Data
  /// In pixels, after scaling.
  public let width: Int
  public let height: Int
  public let capture: FramePayload.Capture
  /// The simulator shares the host's clock.
  public let capturedAt: Date
  /// How long the screenshot took, before scaling and encoding.
  public let captureMs: Int

  public init(
    jpeg: Data, width: Int, height: Int, capture: FramePayload.Capture, capturedAt: Date,
    captureMs: Int
  ) {
    self.jpeg = jpeg
    self.width = width
    self.height = height
    self.capture = capture
    self.capturedAt = capturedAt
    self.captureMs = captureMs
  }

  public var body: Data { jpeg }

  public var headers: [String: String] {
    [
      Header.width: String(width),
      Header.height: String(height),
      Header.capture: capture.rawValue,
      Header.capturedAt: String(Int((capturedAt.timeIntervalSince1970 * 1000).rounded())),
      Header.captureMs: String(captureMs),
    ]
  }

  public init(body: Data, header: (String) -> String?) throws(DriverError) {
    func value<T>(_ name: String, _ parse: (String) -> T?) throws(DriverError) -> T {
      guard let value = header(name).flatMap(parse) else {
        throw DriverError(
          code: .protocolMismatch, message: "A frame without a valid \(name) header")
      }
      return value
    }
    guard !body.isEmpty else {
      throw DriverError(code: .protocolMismatch, message: "A frame without a body")
    }
    self.init(
      jpeg: body,
      width: try value(Header.width) { Int($0) },
      height: try value(Header.height) { Int($0) },
      capture: try value(Header.capture) { FramePayload.Capture(rawValue: $0) },
      capturedAt: try value(Header.capturedAt) {
        Double($0).map { Date(timeIntervalSince1970: $0 / 1000) }
      },
      captureMs: try value(Header.captureMs) { Int($0) }
    )
  }

  /// Header names, lower-case.
  public enum Header {
    public static let width = "x-crampet-frame-width"
    public static let height = "x-crampet-frame-height"
    public static let capture = "x-crampet-frame-capture"
    /// Milliseconds since 1970.
    public static let capturedAt = "x-crampet-frame-captured-at"
    public static let captureMs = "x-crampet-frame-capture-ms"
  }
}
