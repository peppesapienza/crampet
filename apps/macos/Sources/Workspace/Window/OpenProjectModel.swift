import CrampetPrimitives
import Foundation
import Observation

/// Opens a folder the user picked as a project, so a window is only opened for a real checkout and
/// keyed by its root (D60).
@MainActor @Observable
public final class OpenProjectModel {
  public private(set) var isOpening = false
  /// Shown to the user, who dismisses it by setting it to `nil`.
  public var failure: CrampetError?

  private let projects: any ProjectOpening

  public init(projects: some ProjectOpening) {
    self.projects = projects
  }

  /// The checkout to open a window for, or `nil` with `failure` set.
  public func checkout(at folder: URL) async -> CheckoutReference? {
    isOpening = true
    defer { isOpening = false }
    do {
      return CheckoutReference(try await projects.openProject(at: folder))
    } catch is CancellationError {
      return nil
    } catch {
      failure = CrampetError(opening: error)
      return nil
    }
  }
}

extension CrampetError {
  /// `openProject` throws `CrampetError`s; anything else is a bug worth showing as one.
  init(opening error: any Error) {
    self =
      error as? CrampetError
      ?? CrampetError(code: .internal, message: error.localizedDescription)
  }
}
