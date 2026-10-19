import CrampetDriver
import CrampetPrimitives
import ObjectiveC
import UIKit
import XCTest

/// `/v1/screen/frame`: one screenshot, scaled and encoded as a JPEG off the main thread.
///
/// A screenshot takes ~100 ms whatever the output size. On the main actor it holds every command
/// up for that long, and once stalled an `act` for 60 s, so frames are captured off it unless the
/// host asks for the fallback (spike #134, docs/device-layer/ios.md). The router serves frames off
/// the main actor too: only the fallback ever waits for it.
struct FrameCapture: Sendable {
  private let onMain: MainActorFrames

  @MainActor
  init(router: DriverRouter) {
    onMain = MainActorFrames(router: router)
  }

  @concurrent
  func frame(_ payload: FramePayload) async throws(DriverError) -> ScreenFrame {
    let shot =
      switch payload.capture {
      case .offMain: Self.screenshotOffMain()
      case .mainActor: await onMain.screenshot()
      }
    guard let png = shot.png else {
      throw DriverError(
        code: .unsupported, message: "XCUIScreen gave no screenshot off the main thread",
        hint: "Ask for capture: mainActor")
    }
    guard let jpeg = Self.encode(png, scale: payload.scale, quality: payload.quality) else {
      throw DriverError(code: .internal, message: "Couldn't encode the screenshot as a JPEG")
    }
    return ScreenFrame(
      jpeg: jpeg.data, width: jpeg.width, height: jpeg.height, capture: payload.capture,
      capturedAt: shot.takenAt, captureMs: shot.duration.milliseconds)
  }

  /// The public `XCUIScreen` API, called through the Objective-C runtime because Swift marks it
  /// main-actor only (`XCUI_SWIFT_MAIN_ACTOR`). Works on Xcode 27; recheck with each new Xcode.
  private static func screenshotOffMain() -> Shot {
    Shot {
      guard let screenClass = NSClassFromString("XCUIScreen") as? NSObject.Type,
        let screen = screenClass.perform(NSSelectorFromString("mainScreen"))?
          .takeUnretainedValue() as? NSObject,
        let shot = screen.perform(NSSelectorFromString("screenshot"))?.takeUnretainedValue()
          as? NSObject
      else { return nil }
      return shot.value(forKey: "PNGRepresentation") as? Data
    }
  }

  /// `UIGraphicsImageRenderer` is thread-safe, so scaling runs off the main thread too.
  private static func encode(_ png: Data, scale: Double, quality: Double)
    -> (data: Data, width: Int, height: Int)?
  {
    autoreleasepool {
      guard let image = UIImage(data: png) else { return nil }
      let width = max(1, (image.size.width * image.scale * scale).rounded())
      let height = max(1, (image.size.height * image.scale * scale).rounded())
      let format = UIGraphicsImageRendererFormat()
      format.scale = 1
      format.opaque = true
      let size = CGSize(width: width, height: height)
      let scaled = UIGraphicsImageRenderer(size: size, format: format).image { _ in
        image.draw(in: CGRect(origin: .zero, size: size))
      }
      return scaled.jpegData(compressionQuality: quality).map { ($0, Int(width), Int(height)) }
    }
  }
}

/// The fallback: `XCUIScreen.main.screenshot()` on the main actor, at most 2 fps and only while no
/// command runs.
@MainActor
private final class MainActorFrames {
  static let interval = Duration.milliseconds(500)

  private unowned let router: DriverRouter
  private var next = ContinuousClock.now

  init(router: DriverRouter) {
    self.router = router
  }

  /// Captures once no command is running and the last capture is 500 ms old. The age is checked
  /// again when idle: another request may have captured while this one waited.
  func screenshot() async -> FrameCapture.Shot {
    while true {
      try? await Task.sleep(until: next)
      let shot = await router.whenIdle { () -> FrameCapture.Shot? in
        guard ContinuousClock.now >= next else { return nil }
        next = .now + Self.interval
        return FrameCapture.Shot { XCUIScreen.main.screenshot().pngRepresentation }
      }
      if let shot { return shot }
    }
  }
}

extension FrameCapture {
  /// One screenshot as a PNG, `nil` when XCTest gave none.
  struct Shot: Sendable {
    let png: Data?
    let takenAt: Date
    let duration: Duration

    /// Takes it in an autorelease pool of its own: off the main thread nothing else drains the
    /// screenshot's autoreleased objects, ~10 a second.
    init(_ take: () -> Data?) {
      let clock = ContinuousClock()
      let start = clock.now
      takenAt = Date()
      png = autoreleasepool(invoking: take)
      duration = clock.now - start
    }
  }
}
