import CrampetPrimitives
import Foundation

/// CrampetDriver built, as an install ships it (D55, #138): an `.xctestrun` and the
/// `Debug-iphonesimulator/` bundles it names relative to itself, run as they are with no build.
/// `scripts/build-driver-products.sh` makes the folder.
public struct DriverProducts: Sendable, Hashable {
  public let xctestrun: URL

  /// What must be next to the `.xctestrun` for `test-without-building` to run it.
  static let bundles = [runner, "Debug-iphonesimulator/CrampetDriverHost.app"]
  static let runner = "Debug-iphonesimulator/CrampetDriverUITests-Runner.app"
  static let testBundle = runner + "/PlugIns/CrampetDriverUITests.xctest"

  /// The Xcode that built them, from the UI-test bundle's `DTXcode`/`DTXcodeBuild`. Not the runner
  /// app's: it keeps those of Apple's XCTRunner template (27A252a in a 27A266a build, 2026-10-19).
  ///
  /// - Throws: `BUILD_FAILED` when the `Info.plist` is missing or lacks them.
  public func builtWith() throws -> BuiltWith {
    let plist = xctestrun.deletingLastPathComponent().appending(
      path: Self.testBundle + "/Info.plist")
    let info = plist.propertyList ?? [:]
    guard let code = info["DTXcode"] as? String, let version = BuiltWith.version(code),
      let buildVersion = info["DTXcodeBuild"] as? String, !buildVersion.isEmpty
    else {
      throw CrampetError(
        code: .buildFailed,
        message: "\(plist.path(percentEncoded: false)) doesn't say which Xcode built CrampetDriver",
        hint: "Reinstall crampet: its built driver is incomplete")
    }
    return BuiltWith(version: version, buildVersion: buildVersion)
  }

  /// An Xcode as a bundle's `Info.plist` records it.
  public struct BuiltWith: Sendable, Hashable {
    /// Marketing version, e.g. `27.0`.
    public let version: String
    /// e.g. `27A266a`; what tells two Xcodes apart.
    public let buildVersion: String

    public init(version: String, buildVersion: String) {
      self.version = version
      self.buildVersion = buildVersion
    }

    /// `DTXcode` is the version's digits, `MMmp`: `2700` is 27.0, `2641` 26.4.1.
    static func version(_ code: String) -> String? {
      let digits = code.compactMap(\.wholeNumberValue)
      guard code.count == 4, digits.count == 4 else { return nil }
      let major = digits[0] * 10 + digits[1]
      return digits[3] == 0 ? "\(major).\(digits[2])" : "\(major).\(digits[2]).\(digits[3])"
    }
  }
}

extension DriverProducts {
  /// `nil` unless `folder` holds an `.xctestrun` and the bundles.
  public init?(in folder: URL) {
    guard let xctestrun = folder.xctestrunFile,
      Self.bundles.allSatisfy({ folder.appending(path: $0).isFolder })
    else { return nil }
    self.init(xctestrun: xctestrun)
  }
}
