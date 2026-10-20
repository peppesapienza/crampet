import CrampetPrimitives
import CrampetProjects
import Observation

/// One project window's state (D60): its checkout, the project once open, the selection and the
/// inspector. Views bind to it and send it intents.
@MainActor @Observable
public final class ProjectWindowModel {
  public enum Phase: Sendable {
    case opening
    case opened(Project)
    /// A restored window whose checkout moved or no longer reads.
    case failed(CrampetError)
  }

  public let checkout: CheckoutReference
  public private(set) var phase = Phase.opening
  public var route = Route.overview
  public var isInspectorPresented = true
  /// The window opens the checkout in a task keyed by this, so a retry is cancelled with the
  /// window like the first attempt.
  public private(set) var openAttempt = 0

  private let projects: any ProjectOpening

  public init(checkout: CheckoutReference, projects: some ProjectOpening) {
    self.checkout = checkout
    self.projects = projects
  }

  public var project: Project? {
    guard case .opened(let project) = phase else { return nil }
    return project
  }

  /// Opens the checkout again on every window, restored ones included: opening is cheap and reads
  /// `crampet.yaml` as it is now.
  public func open() async {
    phase = .opening
    do {
      phase = .opened(try await projects.openProject(at: checkout.folder))
    } catch is CancellationError {
      return
    } catch {
      phase = .failed(CrampetError(wrapping: error))
    }
  }

  public func retry() {
    openAttempt += 1
  }

  public func toggleInspector() {
    isInspectorPresented.toggle()
  }
}
