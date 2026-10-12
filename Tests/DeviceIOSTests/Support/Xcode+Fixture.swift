import Foundation

@testable import CrampetDeviceIOS

extension Xcode {
  /// Xcode 27.0 (27A266a) at its default location.
  static let xcode27 = Xcode(
    developerDirectory: URL(filePath: "/Applications/Xcode.app/Contents/Developer"),
    version: "27.0", buildVersion: "27A266a")
}
