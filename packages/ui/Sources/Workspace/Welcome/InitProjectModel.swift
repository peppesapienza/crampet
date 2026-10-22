import CrampetPrimitives
import CrampetProjects
import Foundation
import Observation

/// The init wizard for one folder: what Crampet found there, the app to test, then writing
/// `.crampet/` (as `crampet init` does).
@MainActor @Observable
public final class InitProjectModel: Identifiable {
  public enum Phase: Sendable {
    /// Asking `xcodebuild` about the folder's schemes, which takes seconds.
    case inspecting
    case ready
    case creating
  }

  public let folder: URL
  public private(set) var phase = Phase.inspecting
  /// What the folder holds; `nil` until inspected, and after an inspection that failed.
  public private(set) var descriptor: ProjectDescriptor?
  /// Why the folder can't be set up, when what it holds isn't something Crampet tests.
  public private(set) var unsupported: CrampetError?
  /// The last failure, of inspecting or creating, until the next attempt.
  public private(set) var failure: CrampetError?
  /// One of the descriptor's targets.
  public var selectedTarget: AppTarget?

  private let projects: any ProjectInitializing

  public init(folder: URL, projects: some ProjectInitializing) {
    self.folder = folder
    self.projects = projects
  }

  public var name: String { folder.lastPathComponent }

  public var canCreate: Bool { phase == .ready && unsupported == nil && selectedTarget != nil }

  public func inspect() async {
    phase = .inspecting
    failure = nil
    do {
      let descriptor = try await projects.inspect(at: folder)
      self.descriptor = descriptor
      do {
        try descriptor.checkSupported()
        unsupported = nil
      } catch {
        unsupported = error
      }
      selectedTarget = descriptor.targets.first
      phase = .ready
    } catch is CancellationError {
      return
    } catch {
      failure = CrampetError(wrapping: error)
      phase = .ready
    }
  }

  /// Writes `.crampet/` for the selected app.
  ///
  /// - Returns: The new project's checkout, or `nil` with `failure` set.
  public func create() async -> CheckoutReference? {
    guard canCreate, case .ios(let ios)? = selectedTarget else { return nil }
    phase = .creating
    defer { phase = .ready }
    do {
      let project = try await projects.initProject(
        at: folder, scheme: ios.scheme, bundleID: ios.bundleID, device: nil)
      return CheckoutReference(project)
    } catch is CancellationError {
      return nil
    } catch {
      failure = CrampetError(wrapping: error)
      return nil
    }
  }
}
