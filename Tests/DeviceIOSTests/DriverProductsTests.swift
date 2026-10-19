import CrampetPrimitives
import Foundation
import Testing

@testable import CrampetDeviceIOS

/// Which Xcode built an install's driver, read from bundles laid out in a temporary folder.
final class DriverProductsTests {
  let folder = FileManager.default.temporaryDirectory.appending(
    path: "crampet-driver-products-\(UUID())", directoryHint: .isDirectory)

  init() throws {
    try folder.makeDriverProducts()
  }

  deinit {
    try? FileManager.default.removeItem(at: folder)
  }

  func writeInfo(_ info: [String: String], in bundle: String) throws {
    let xml = try PropertyListSerialization.data(fromPropertyList: info, format: .xml, options: 0)
    try folder.write(String(decoding: xml, as: UTF8.self), to: bundle + "/Info.plist")
  }

  /// As a 27A266a build leaves them: the runner app keeps the XCTRunner template's build.
  @Test func theTestBundleSaysWhichXcodeBuiltThem() throws {
    try writeInfo(["DTXcode": "2700", "DTXcodeBuild": "27A252a"], in: DriverProducts.runner)
    try writeInfo(["DTXcode": "2700", "DTXcodeBuild": "27A266a"], in: DriverProducts.testBundle)
    let products = try #require(DriverProducts(in: folder))
    #expect(products.xctestrun == folder.appending(path: "CrampetDriver.xctestrun"))
    #expect(
      try products.builtWith()
        == DriverProducts.BuiltWith(version: "27.0", buildVersion: "27A266a"))
  }

  @Test func withoutTheKeysItFails() throws {
    try writeInfo(["DTXcode": "2700"], in: DriverProducts.testBundle)
    let products = try #require(DriverProducts(in: folder))
    let error = #expect(throws: CrampetError.self) { try products.builtWith() }
    #expect(error?.code == .buildFailed)
    #expect(error?.message.contains("CrampetDriverUITests.xctest/Info.plist") == true)
  }

  @Test func withoutAnInfoPlistItFails() throws {
    let products = try #require(DriverProducts(in: folder))
    #expect(throws: CrampetError.self) { try products.builtWith() }
  }

  @Test(arguments: [
    ("2700", "27.0"), ("2710", "27.1"), ("2641", "26.4.1"), ("0940", "9.4"),
  ])
  func dtXcodeIsTheVersionsDigits(code: String, version: String) {
    #expect(DriverProducts.BuiltWith.version(code) == version)
  }

  @Test(arguments: ["", "270", "27000", "27a0"])
  func otherDTXcodesAreRejected(code: String) {
    #expect(DriverProducts.BuiltWith.version(code) == nil)
  }
}
