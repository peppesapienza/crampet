import CrampetPrimitives
import CrampetProcesses
import CrampetProjects
import Foundation

/// The `XcodeProjectReader` port on `xcodebuild`: `-list -json` for a container's schemes, and
/// `-showBuildSettings -json` for the apps a scheme builds.
///
/// Both load the project as Xcode does, so a project with Swift packages may resolve them first;
/// hence the generous timeout.
public struct XcodebuildProjectReader: XcodeProjectReader {
  public let runner: any ProcessRunning
  public let timeout: Duration

  public init(runner: some ProcessRunning = ProcessRunner(), timeout: Duration = .seconds(300)) {
    self.runner = runner
    self.timeout = timeout
  }

  public func schemes(in container: ProjectConfig.IOSTarget.Container, root: URL) async throws
    -> [String]
  {
    try await xcodebuild(
      ["-list", "-json"] + container.xcodebuildArguments(root: root),
      as: SchemeList.self, for: "`\(container.path)`"
    ).schemes
  }

  public func apps(
    of scheme: String, in container: ProjectConfig.IOSTarget.Container, root: URL
  ) async throws -> [XcodeApp] {
    // The simulator SDK, so a multiplatform target reports its iOS settings; no `-configuration`,
    // so it's the one the scheme's Run action uses. `-list` already resolved the packages.
    try await xcodebuild(
      ["-showBuildSettings", "-json", "-sdk", "iphonesimulator", "-skipPackageUpdates"]
        + ["-scheme", scheme] + container.xcodebuildArguments(root: root),
      as: [TargetSettings].self, for: "scheme `\(scheme)`"
    ).compactMap(XcodeApp.init)
  }

  /// Runs `xcodebuild <arguments>` and decodes its JSON output; `subject` names what was asked
  /// about, for the error.
  private func xcodebuild<Output: Decodable>(
    _ arguments: [String], as _: Output.Type, for subject: String
  ) async throws -> Output {
    let output: Data
    do {
      output = try await runner.run(.xcrun(["xcodebuild"] + arguments), timeout: timeout).stdout
    } catch let error as CrampetError
      where error.code == .processFailed && error.message.isMissingXcode
    {
      throw CrampetError.toolchainMissing(error.message)
    }
    guard let decoded = try? JSONDecoder().decode(Output.self, from: output) else {
      throw CrampetError(
        code: .processFailed,
        message: "Unexpected `xcodebuild \(arguments[0])` output for \(subject): "
          + output.tailText(maxLength: 500))
    }
    return decoded
  }
}

// MARK: - xcodebuild's JSON

/// `xcodebuild -list -json`: `{ "project": { "schemes": […] } }`, or `"workspace"` for a workspace.
private struct SchemeList: Decodable {
  struct Container: Decodable {
    let schemes: [String]?
  }

  let project: Container?
  let workspace: Container?

  var schemes: [String] { (workspace ?? project)?.schemes ?? [] }
}

/// An entry of `xcodebuild -showBuildSettings -json`: a target the scheme builds and the settings
/// that tell an iOS app.
private struct TargetSettings: Decodable {
  struct Settings: Decodable {
    let productType: String?
    let bundleID: String?
    let supportedPlatforms: String?
    let configuration: String?

    enum CodingKeys: String, CodingKey {
      case productType = "PRODUCT_TYPE"
      case bundleID = "PRODUCT_BUNDLE_IDENTIFIER"
      case supportedPlatforms = "SUPPORTED_PLATFORMS"
      case configuration = "CONFIGURATION"
    }
  }

  let target: String
  let buildSettings: Settings
}

extension XcodeApp {
  /// An app for the iOS simulator, or `nil` for any other product (a framework, a test bundle, an
  /// extension, a macOS app) or one missing a setting.
  fileprivate init?(_ entry: TargetSettings) {
    let settings = entry.buildSettings
    guard settings.productType == "com.apple.product-type.application",
      settings.supportedPlatforms?.split(separator: " ").contains("iphonesimulator") == true,
      let bundleID = settings.bundleID, !bundleID.isEmpty,
      let configuration = settings.configuration, !configuration.isEmpty
    else { return nil }
    self.init(target: entry.target, bundleID: bundleID, configuration: configuration)
  }
}

extension String {
  /// Whether a failed `xcrun xcodebuild` says there's no usable Xcode (only the Command Line Tools,
  /// or none).
  fileprivate var isMissingXcode: Bool {
    contains("requires Xcode") || contains("unable to find utility")
      || contains("active developer directory")
  }
}
