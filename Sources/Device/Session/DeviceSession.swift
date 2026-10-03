import CrampetPrimitives
import Foundation

/// One app on one device, as agents and the runner see it: snapshots with refs, and actions on
/// elements of the latest snapshot (docs/05-device-layer.md §1).
///
/// - Refs are numbered across the whole session (the second snapshot continues where the first
///   stopped), so a ref from an older snapshot is never mistaken for a different element of the
///   latest one: it's rejected as stale.
/// - Actions go by identity: the session turns the node into an `ElementQuery` and the driver
///   re-finds it at action time. Coordinates from a snapshot are never sent.
/// - After an action the session waits for the screen to settle and reports whether it changed
///   (the effect check of §1.1, step 5).
public actor DeviceSession<Driver: UIDriver> {
  /// What an action did, and the screen after it.
  public struct ActionReport: Sendable {
    public let outcome: ActionOutcome?
    /// Whether the settled screen differs from the one the action started from.
    public let changed: Bool
    /// The settled screen; also the session's latest snapshot.
    public let snapshot: Snapshot
  }

  public nonisolated let appID: String
  private let driver: Driver
  private let actionTimeout: Duration
  private let settleTimeout: Duration
  private let pollInterval: Duration

  /// The snapshot refs are resolved against.
  public private(set) var latest: Snapshot?
  private var generation = 0

  /// - Parameters:
  ///   - actionTimeout: How long the driver may wait for an element to be actionable.
  ///   - settleTimeout: How long to wait for the screen to change and settle after an action.
  public init(
    appID: String, driver: Driver, actionTimeout: Duration = .seconds(3),
    settleTimeout: Duration = .seconds(3), pollInterval: Duration = .milliseconds(250)
  ) {
    self.appID = appID
    self.driver = driver
    self.actionTimeout = actionTimeout
    self.settleTimeout = settleTimeout
    self.pollInterval = pollInterval
  }

  /// Takes a snapshot and makes it the one refs resolve against.
  @discardableResult
  public func observe() async throws -> Snapshot {
    let snapshot = try await takeSnapshot()
    latest = snapshot
    return snapshot
  }

  /// Taps the element `ref` of the latest snapshot.
  public func tap(_ ref: ElementRef) async throws -> ActionReport {
    try await act(.tap, on: ref)
  }

  /// Replaces the text of the field `ref` of the latest snapshot with `text`.
  public func fill(_ ref: ElementRef, with text: String) async throws -> ActionReport {
    try await act(.typeText(text, replace: true), on: ref)
  }

  public func hideKeyboard() async throws -> ActionReport {
    let before = try await current()
    try await driver.hideKeyboard(in: appID)
    return try await settle(after: before, outcome: nil)
  }

  /// The node `ref` names in the latest snapshot.
  ///
  /// - Throws: `INVALID_ARGS` when there's no snapshot yet, or `ref` isn't in the latest one
  ///   (stale or made up); `UNSUPPORTED` for a system surface (alerts need their own tool).
  public func element(_ ref: ElementRef) throws -> ElementNode {
    guard let latest else {
      throw CrampetError(
        code: .invalidArguments, message: "There's no screen yet", hint: "Call observe first")
    }
    guard let (node, isSystem) = latest.element(ref) else {
      throw CrampetError(
        code: .invalidArguments,
        message: "\(ref) isn't on the latest screen (snapshot \(latest.generation))",
        hint: "Use a ref from the most recent screen, or call observe")
    }
    guard !isSystem else {
      throw CrampetError(
        code: .unsupported,
        message: "\(ref) is on a system surface (an alert, a prompt or the keyboard)",
        hint: "System alerts can't be acted on yet")
    }
    return node
  }

  private func act(_ action: ElementAction, on ref: ElementRef) async throws -> ActionReport {
    let node = try element(ref)
    guard let before = latest, let query = before.query(for: node) else {
      throw CrampetError(
        code: .unsupported,
        message: "\(ref) has no identifier, label or text, so it can't be found again safely",
        hint: "Act on a labelled element instead")
    }
    let outcome = try await driver.act(
      action, on: .element(query, expectedFrame: node.frame), in: appID, timeout: actionTimeout)
    return try await settle(after: before, outcome: outcome)
  }

  /// Polls until the screen differs from `before` and two snapshots in a row agree, or until
  /// `settleTimeout`; the last snapshot becomes `latest`.
  private func settle(after before: Snapshot, outcome: ActionOutcome?) async throws
    -> ActionReport
  {
    let clock = ContinuousClock()
    let deadline = clock.now + settleTimeout
    var previous: Snapshot?
    // Every poll numbers its refs from the same point; only the one returned is kept.
    generation += 1
    let firstRef = before.lastRefNumber + 1
    while true {
      let snapshot = try await driver.snapshot(
        of: appID, generation: generation, firstRef: firstRef)
      let changed = !snapshot.sameContent(as: before)
      let settled = previous.map(snapshot.sameContent(as:)) ?? false
      if (changed && settled) || clock.now >= deadline {
        latest = snapshot
        return ActionReport(outcome: outcome, changed: changed, snapshot: snapshot)
      }
      previous = snapshot
      try await Task.sleep(for: pollInterval)
    }
  }

  private func current() async throws -> Snapshot {
    if let latest { return latest }
    return try await observe()
  }

  private func takeSnapshot() async throws -> Snapshot {
    generation += 1
    let firstRef = (latest?.lastRefNumber ?? 0) + 1
    return try await driver.snapshot(of: appID, generation: generation, firstRef: firstRef)
  }
}
