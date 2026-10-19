import Observation

/// The checkouts with a project window open, app-wide: Welcome opens when the last one closes
/// (docs/09-macos-app.md, Scenes).
@MainActor @Observable
public final class OpenCheckouts {
  public private(set) var checkouts: Set<CheckoutReference> = []

  public init() {}

  public var isEmpty: Bool { checkouts.isEmpty }

  public func opened(_ checkout: CheckoutReference) {
    checkouts.insert(checkout)
  }

  public func closed(_ checkout: CheckoutReference) {
    checkouts.remove(checkout)
  }
}
