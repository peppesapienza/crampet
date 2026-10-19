import Foundation

@testable import CrampetDeviceIOS

extension URL {
  /// Lays out this folder as `scripts/build-driver-products.sh` ships it, with empty bundles.
  func makeDriverProducts(xctestrun: String = "CrampetDriver.xctestrun") throws {
    try write("", to: xctestrun)
    for bundle in DriverProducts.bundles {
      try FileManager.default.createDirectory(
        at: appending(path: bundle), withIntermediateDirectories: true)
    }
  }
}
