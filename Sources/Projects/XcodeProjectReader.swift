import Foundation

/// What an Xcode project or workspace builds, which its files alone don't tell reliably: its
/// schemes and the iOS apps each one builds. `ProjectInspector` asks it; DeviceIOS implements it
/// on `xcodebuild` (`XcodebuildProjectReader`).
public protocol XcodeProjectReader: Sendable {
  /// The schemes in `container`, a path relative to `root`: shared ones and the user's own.
  func schemes(in container: ProjectConfig.IOSTarget.Container, root: URL) async throws
    -> [String]

  /// The iOS apps building `scheme` produces, each in the configuration the scheme runs it with.
  /// Empty when the scheme builds no app (a framework, tests, a macOS app).
  func apps(of scheme: String, in container: ProjectConfig.IOSTarget.Container, root: URL)
    async throws -> [XcodeApp]
}

/// An iOS app target a scheme builds.
public struct XcodeApp: Sendable, Hashable {
  /// The Xcode target's name.
  public let target: String
  public let bundleID: String
  /// The build configuration of the scheme's Run action: `Debug` unless the project says otherwise.
  public let configuration: String

  public init(target: String, bundleID: String, configuration: String) {
    self.target = target
    self.bundleID = bundleID
    self.configuration = configuration
  }
}
