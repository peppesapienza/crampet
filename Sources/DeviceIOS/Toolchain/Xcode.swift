import CrampetDevice
import CrampetPrimitives
import CrampetProcesses
import Foundation

/// The selected Xcode (`xcode-select -p` / `DEVELOPER_DIR`), as reported by its tools.
public struct Xcode: Hashable, Sendable {
  /// e.g. `/Applications/Xcode.app/Contents/Developer`.
  public let developerDirectory: URL
  /// Marketing version, e.g. `27.0`.
  public let version: String
  /// Build version, e.g. `27A266a`. Keys the CrampetDriver build cache.
  public let buildVersion: String

  public init(developerDirectory: URL, version: String, buildVersion: String) {
    self.developerDirectory = developerDirectory
    self.version = version
    self.buildVersion = buildVersion
  }

  /// The oldest Xcode Crampet supports: the driver and the fixture use Xcode 27's SDK.
  static let minimumMajorVersion = 27

  /// - Throws: `TOOLCHAIN_MISSING` when this Xcode is older than `minimumMajorVersion`.
  public func checkSupported() throws {
    guard let major = OSVersion(version)?.components.first, major >= Self.minimumMajorVersion
    else {
      throw CrampetError.toolchainMissing(
        """
        Xcode \(version) (\(buildVersion)) is too old: Crampet needs Xcode \
        \(Self.minimumMajorVersion) or later
        """)
    }
  }

  /// Asks `xcode-select -p` and `xcodebuild -version`. Throws `TOOLCHAIN_MISSING` when either fails
  /// (no Xcode, or only the Command Line Tools selected).
  public static func current(runner: some ProcessRunning = ProcessRunner()) async throws -> Xcode {
    let select = try await toolOutput(
      runner, ProcessCommand(URL(filePath: "/usr/bin/xcode-select"), ["-p"]))
    let developerDirectory = URL(
      filePath: select.trimmingCharacters(in: .whitespacesAndNewlines), directoryHint: .isDirectory)
    let versionText = try await toolOutput(runner, .xcrun(["xcodebuild", "-version"]))
    guard let (version, build) = parseVersion(versionText) else {
      throw CrampetError(
        code: .toolchainMissing,
        message: "Unexpected `xcodebuild -version` output: \(versionText)")
    }
    return Xcode(developerDirectory: developerDirectory, version: version, buildVersion: build)
  }

  /// Parses `Xcode 27.0\nBuild version 27A266a`.
  static func parseVersion(_ output: String) -> (version: String, build: String)? {
    var version: String?
    var build: String?
    for line in output.split(whereSeparator: \.isNewline) {
      if line.hasPrefix("Xcode ") {
        version = String(line.dropFirst("Xcode ".count)).trimmingCharacters(in: .whitespaces)
      } else if line.hasPrefix("Build version ") {
        build = String(line.dropFirst("Build version ".count)).trimmingCharacters(in: .whitespaces)
      }
    }
    guard let version, let build, !version.isEmpty, !build.isEmpty else { return nil }
    return (version, build)
  }

  /// The app that shows simulators: `DeviceHub.app` (Xcode 27+, in `<Xcode.app>/Contents/
  /// Applications`), else `Simulator.app` (in the developer directory); `nil` if neither exists.
  public func deviceViewerApp(
    fileExists: (URL) -> Bool = { FileManager.default.fileExists(atPath: $0.path) }
  ) -> URL? {
    let candidates = [
      developerDirectory.deletingLastPathComponent().appending(path: "Applications/DeviceHub.app"),
      developerDirectory.appending(path: "Applications/Simulator.app"),
    ]
    return candidates.first(where: fileExists)
  }

  private static func toolOutput(_ runner: some ProcessRunning, _ command: ProcessCommand)
    async throws -> String
  {
    do {
      return try await runner.run(command, timeout: .seconds(30)).stdoutText
    } catch let error as CrampetError where error.code == .processFailed {
      throw CrampetError.toolchainMissing(error.message)
    }
  }
}

extension CrampetError {
  /// `TOOLCHAIN_MISSING`: no Xcode, only the Command Line Tools selected, or an old Xcode.
  static func toolchainMissing(_ message: String) -> CrampetError {
    CrampetError(
      code: .toolchainMissing, message: message,
      hint: """
        Install Xcode \(Xcode.minimumMajorVersion) or later and select it with \
        `sudo xcode-select -s /Applications/Xcode.app`.
        """)
  }
}
