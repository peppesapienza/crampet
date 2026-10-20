import Observation

/// The checkouts with a project window open, app-wide: Welcome opens when the last one closes
/// (docs/09-macos-app.md, Scenes).
@MainActor @Observable
public final class OpenCheckouts {
  private var checkouts: Set<CheckoutReference> = []

  public init() {}

  public func opened(_ checkout: CheckoutReference) {
    checkouts.insert(checkout)
  }

  /// Returns whether it was the last project window, so Welcome opens again.
  @discardableResult
  public func closed(_ checkout: CheckoutReference) -> Bool {
    checkouts.remove(checkout)
    return checkouts.isEmpty
  }
}
