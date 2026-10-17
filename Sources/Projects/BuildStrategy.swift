import CrampetPrimitives
import Foundation

/// An app built from a project's sources, ready to install on a device (docs/03-domain-model.md,
/// Projects).
public struct Build: Sendable, Hashable {
  public let target: AppTarget
  /// A hash of the built app, as 16 hex digits: the same fingerprint is the same app, so a run
  /// records it (`Run.Setup.build`) and two runs tell whether the app under test changed (D47).
  public let fingerprint: String
  /// What installs on a device: the `.app` for iOS. A copy that belongs to the caller, so a later
  /// build of the same checkout can't change it while it installs; the strategy deletes it after
  /// a day (D48).
  public let artifact: URL
  /// When the build finished; one with nothing to do finishes quickly.
  public let createdAt: Date

  public init(target: AppTarget, fingerprint: String, artifact: URL, createdAt: Date) {
    self.target = target
    self.fingerprint = fingerprint
    self.artifact = artifact
    self.createdAt = createdAt
  }
}

/// Builds a project's app for a platform's simulator or emulator (docs/02-architecture.md §5). The
/// platform's own build tool decides what to rebuild (D47): a strategy keeps its build output
/// between builds, so one with nothing to do is quick. DeviceIOS implements it on `xcodebuild`.
public protocol BuildStrategy: Sendable {
  /// Builds the app `target` describes from the project at `root`, incrementally unless `force`,
  /// which builds from clean.
  ///
  /// - Parameters:
  ///   - project: Whose build output to use, kept per checkout of the project.
  ///   - root: The folder that holds `.crampet/`, which the target's paths are relative to.
  /// - Throws: `BUILD_FAILED` with the build log's path in the hint, `TOOLCHAIN_MISSING` without
  ///   the platform's tools, and `UNSUPPORTED` for another platform's target.
  func build(_ target: AppTarget, of project: ProjectID, at root: URL, force: Bool) async throws
    -> Build
}
