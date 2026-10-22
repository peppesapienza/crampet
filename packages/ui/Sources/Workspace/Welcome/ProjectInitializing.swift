import CrampetProjects
import Foundation

/// What the init wizard asks of Engine: what a folder holds, then making it a project. `Engine`
/// conforms; previews and tests pass fakes.
public protocol ProjectInitializing: Sendable {
  /// - Throws: A `CrampetError`, e.g. when `root` isn't a folder or `xcodebuild` doesn't answer.
  func inspect(at root: URL) async throws -> ProjectDescriptor

  /// - Throws: A `CrampetError`, e.g. when `root` is already a project or no scheme matches.
  func initProject(at root: URL, scheme: String?, bundleID: String?, device model: String?)
    async throws -> Project
}
