import CrampetPrimitives
import CrampetProjects
import Foundation
import Observation

/// The init wizard for one folder: what Crampet found there, the app to test, then writing
/// `.crampet/` (as `crampet init` does).
@MainActor @Observable
public final class InitProjectModel {
  public enum Phase: Sendable {
    /// Asking `xcodebuild` about the folder's schemes, which takes seconds.
    case inspecting
    case inspected(ProjectDescriptor)
    case creating(ProjectDescriptor)
    case created(CheckoutReference)
    /// `descriptor` is there when the folder was inspected and creating failed, so the user can
    /// choose again.
    case failed(CrampetError, ProjectDescriptor?)
  }

  public let folder: URL
  public private(set) var phase = Phase.inspecting
  /// The app to test, as an index into the descriptor's targets.
  public var selectedTarget = 0

  private let projects: any ProjectInitializing

  public init(folder: URL, projects: some ProjectInitializing) {
    self.folder = folder
    self.projects = projects
  }

  public var name: String { folder.lastPathComponent }

  public var descriptor: ProjectDescriptor? {
    switch phase {
    case .inspected(let descriptor), .creating(let descriptor), .failed(_, let descriptor?):
      descriptor
    case .inspecting, .created, .failed(_, nil): nil
    }
  }

  /// Why the folder can't be set up, when what it holds isn't something Crampet tests.
  public var unsupported: CrampetError? {
    guard let descriptor else { return nil }
    do {
      try descriptor.checkSupported()
      return nil
    } catch {
      return error
    }
  }

  public var canCreate: Bool {
    switch phase {
    case .inspected, .failed(_, .some): unsupported == nil
    case .inspecting, .creating, .created, .failed(_, nil): false
    }
  }

  public func inspect() async {
    phase = .inspecting
    do {
      let descriptor = try await projects.inspect(at: folder)
      selectedTarget = 0
      phase = .inspected(descriptor)
    } catch is CancellationError {
      return
    } catch {
      phase = .failed(CrampetError(wrapping: error), nil)
    }
  }

  /// Writes `.crampet/` for the selected app, with the newest iPhone simulator pinned.
  public func create() async {
    guard canCreate, let descriptor, descriptor.targets.indices.contains(selectedTarget) else {
      return
    }
    let target = descriptor.targets[selectedTarget]
    phase = .creating(descriptor)
    do {
      switch target {
      case .ios(let ios):
        let project = try await projects.initProject(
          at: folder, scheme: ios.scheme, bundleID: ios.bundleID, device: nil)
        phase = .created(CheckoutReference(project))
      }
    } catch is CancellationError {
      phase = .inspected(descriptor)
    } catch {
      phase = .failed(CrampetError(wrapping: error), descriptor)
    }
  }
}
