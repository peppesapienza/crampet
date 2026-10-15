import CrampetPrimitives
import Foundation

extension DriverBuild {
  /// Where CrampetDriver's sources are: a repo-shaped root holding `drivers/ios` and
  /// `Sources/Driver`, for `sourceRoot`.
  ///
  /// For now, the Crampet checkout this module was compiled in, as `swift run crampet` and the
  /// tests use it. Where an installed CLI or the app finds them is open (O1, #14); this is the one
  /// place that changes when it's decided.
  ///
  /// - Throws: `BUILD_FAILED` when that checkout doesn't have them (it moved, or this is an
  ///   installed build).
  public static func defaultSourceRoot() throws -> URL {
    // Sources/DeviceIOS/XCUITest/<this file> → the checkout.
    let checkout = URL(filePath: #filePath).deletingLastPathComponent()
      .deletingLastPathComponent().deletingLastPathComponent().deletingLastPathComponent()
    let project = checkout.appending(path: "drivers/ios/CrampetDriver.xcodeproj")
    guard FileManager.default.fileExists(atPath: project.path(percentEncoded: false)) else {
      throw CrampetError(
        code: .buildFailed,
        message: "CrampetDriver's sources aren't at \(checkout.path(percentEncoded: false))",
        hint: """
          For now crampet builds the driver from the Crampet checkout it was built in: run it from \
          a checkout with `swift run crampet` (O1, #14)
          """)
    }
    return checkout
  }
}
