import CrampetPrimitives
import Foundation

/// One app on one device, as agents and the runner see it: snapshots with refs, and actions on
/// elements of the latest snapshot (docs/05-device-layer.md §1).
///
/// - Refs belong to the session (`SessionRefs`): an element keeps its ref while it's unmistakably
///   the same element, so agents can batch actions; otherwise refs are new and never reused, so a
///   ref from an older snapshot is never mistaken for a different element: it's rejected as stale.
/// - Actions go by identity: the session turns the node into an `ElementQuery` and the driver
///   re-finds it at action time. Coordinates from a snapshot are never sent.
/// - After an action the session waits for the screen to settle and reports whether it changed
///   (the effect check of §1.1, step 5).
/// - Calls run one at a time, in the order they arrive. Each waits for the previous call to
///   finish, settle and waits included, so overlapping
///   requests (an MCP client sending a batch concurrently, a UI preview observing during an action)
///   can't interleave their snapshots and refs. A queued action resolves its ref against the
///   screen at its turn, so one planned on an earlier screen gets a stale-ref error rather than a
///   different element. Cancelling a waiting call removes it from the queue without running it.
public actor DeviceSession {
  /// What an action did, and the screen after it.
  public struct ActionReport: Sendable {
    public let outcome: ActionOutcome?
    /// Whether the settled screen differs from the one the action started from.
    public let changed: Bool
    /// The settled screen; also the session's latest snapshot.
    public let snapshot: Snapshot
  }

  /// How a wait ended, and the screen it ended on.
  public struct WaitReport: Sendable {
    /// Whether the condition held; `false` means the wait timed out.
    public let held: Bool
    /// The last screen polled; also the session's latest snapshot.
    public let snapshot: Snapshot
  }

  /// Which way content comes into view: `down` reveals what's below, towards the end of a list.
  public enum ScrollDirection: String, Sendable, CaseIterable {
    case up, down, left, right
  }

  private static let maxPollInterval: Duration = .seconds(1)
  /// A 300-point drag over this long still flings: on the fixture's list the content coasts about
  /// as far again for ~2 s, and `settle` waits for it to stop. Holding before lifting off doesn't
  /// stop the coasting with XCTest's synthesised touches (measured 2026-10-08).
  private static let swipeDuration: Duration = .milliseconds(500)

  public nonisolated let appID: String
  private let driver: any UIDriver
  private let actionTimeout: Duration
  private let settleTimeout: Duration
  private let pollInterval: Duration

  /// The snapshot refs are resolved against.
  public private(set) var latest: Snapshot?
  private var generation = 0
  private var refs = SessionRefs()
  /// Whether a call holds the session; calls waiting for it, oldest first.
  private var busy = false
  private var waiting: [(id: UUID, turn: CheckedContinuation<Void, any Error>)] = []

  /// - Parameters:
  ///   - actionTimeout: How long the driver may wait for an element to be actionable.
  ///   - settleTimeout: How long to wait for the screen to change and settle after an action.
  public init(
    appID: String, driver: some UIDriver, actionTimeout: Duration = .seconds(3),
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
    try await inTurn { try await self.takeAndCommit() }
  }

  /// Taps the element `ref` of the latest snapshot.
  public func tap(_ ref: ElementRef) async throws -> ActionReport {
    try await inTurn { try await self.act(.tap, on: ref) }
  }

  /// Replaces the text of the field `ref` of the latest snapshot with `text`.
  public func fill(_ ref: ElementRef, with text: String) async throws -> ActionReport {
    try await type(text, into: ref, replace: true)
  }

  /// Types `text` into the field `ref` of the latest snapshot, after clearing it when `replace`.
  public func type(_ text: String, into ref: ElementRef, replace: Bool) async throws
    -> ActionReport
  {
    try await inTurn { try await self.act(.typeText(text, replace: replace), on: ref) }
  }

  /// Taps a point of the screen, in points. Only for a flow's explicit `point` selectors (grade
  /// F): everything else is tapped by identity.
  public func tap(at point: Point) async throws -> ActionReport {
    try await inTurn {
      let before = try await self.current()
      let outcome = try await self.driver.act(
        .tap, on: .point(point), in: self.appID, timeout: self.actionTimeout)
      return try await self.settle(after: before, outcome: outcome)
    }
  }

  /// The alert-style prompt showing now, the system's or the app's own; `nil` when there's none.
  public func alert() async throws -> DeviceAlert? {
    try await inTurn { try await self.driver.alert(in: self.appID, timeout: .zero) }
  }

  /// Answers the prompt showing, waiting up to `timeout` for one, then settles.
  ///
  /// - Throws: `ALERT_NOT_FOUND` when none shows in time.
  @discardableResult
  public func handleAlert(_ action: DeviceAlert.Action, timeout: Duration) async throws
    -> ActionReport
  {
    try await inTurn {
      let before = try await self.current()
      _ = try await self.driver.handleAlert(action, in: self.appID, timeout: timeout)
      return try await self.settle(after: before, outcome: nil)
    }
  }

  @discardableResult
  public func hideKeyboard() async throws -> ActionReport {
    try await inTurn {
      let before = try await self.current()
      try await self.driver.hideKeyboard(in: self.appID)
      return try await self.settle(after: before, outcome: nil)
    }
  }

  /// Polls the screen until `condition` holds or `timeout` passes, every `pollInterval` at first
  /// and backing off to a second; never sleeps past the deadline. The first snapshot is taken
  /// right away, and the last one becomes `latest` whether the condition held or not, so a caller
  /// can act on its refs or report it. A throwing `condition` ends the wait.
  public func waitUntil(
    timeout: Duration, _ condition: @Sendable (Snapshot) throws -> Bool
  ) async throws -> WaitReport {
    try await inTurn {
      let ((snapshot, memory), held) = try await self.poll(timeout: timeout) {
        let taken = try await self.takeSnapshot()
        return (taken, try condition(taken.0))
      }
      try self.commit(snapshot, memory)
      return WaitReport(held: held, snapshot: snapshot)
    }
  }

  /// Whether the app runs, and in the foreground.
  public func appState() async throws -> AppState {
    try await inTurn { try await self.driver.appState(of: self.appID) }
  }

  /// Polls until the app is in the foreground, as `waitUntil` polls the screen: after a launch,
  /// which returns before the driver sees the app.
  ///
  /// - Throws: `APP_NOT_RUNNING` when it isn't after `timeout`.
  public func waitUntilForeground(timeout: Duration) async throws {
    try await inTurn {
      let (state, held) = try await self.poll(timeout: timeout) {
        let state = try await self.driver.appState(of: self.appID)
        return (state, state == .foreground)
      }
      guard held else {
        throw CrampetError(
          code: .appNotRunning,
          message: "\(self.appID) isn't in the foreground after \(timeout): it's \(state.rawValue)")
      }
    }
  }

  /// Scrolls one swipe so that content `direction` of what's shown comes into view, then settles.
  /// The swipe runs through the middle of `container` (an element of the latest snapshot), by
  /// default the largest scroll view on screen, else the screen. `changed` false means the
  /// content didn't move: it was already at that end.
  ///
  /// A raw swipe inside an area, not an action on an element: nothing is aimed at a point taken
  /// from the snapshot, so nothing can be hit by mistake if the layout moved.
  public func scroll(_ direction: ScrollDirection, in container: ElementRef? = nil) async throws
    -> ActionReport
  {
    try await inTurn {
      let before = try await self.current()
      let screen = Rect(size: before.screen)
      let frame = try container.map { try self.element($0).frame } ?? before.scrollArea(direction)
      guard let area = frame.intersection(screen) else {
        throw CrampetError(
          code: .invalidArguments, message: "\(container?.description ?? "It") is off screen",
          hint: "Scroll its parent first")
      }
      let (start, end) = area.swipe(direction)
      try await self.driver.swipe(from: start, to: end, duration: Self.swipeDuration)
      return try await self.settle(after: before, outcome: nil)
    }
  }

  /// The node `ref` names in the latest snapshot.
  ///
  /// - Throws: `INVALID_ARGS` when there's no snapshot yet, or `ref` isn't in the latest one
  ///   (stale or made up); `UNSUPPORTED` for a system surface (alerts need their own tool).
  public func element(_ ref: ElementRef) throws -> ElementNode {
    let (nodes, isSystem) = try path(to: ref)
    guard !isSystem else {
      throw CrampetError(
        code: .unsupported,
        message: "\(ref) is on a system surface (an alert, a prompt or the keyboard)",
        hint: "System alerts can't be acted on yet")
    }
    return nodes[0]
  }

  /// The fingerprint of the element `ref` names in the latest snapshot, system surfaces included.
  /// Its strings aren't redacted: the session doesn't know the secrets typed.
  ///
  /// - Throws: `INVALID_ARGS` when there's no snapshot yet, or `ref` isn't in the latest one.
  public func fingerprint(of ref: ElementRef) throws -> ElementFingerprint {
    let (nodes, isSystem) = try path(to: ref)
    return ElementFingerprint(path: nodes, isSystem: isSystem)
  }

  /// `Snapshot.path(to:)` in the latest snapshot.
  ///
  /// - Throws: `INVALID_ARGS` when there's no snapshot yet, or `ref` isn't in the latest one
  ///   (stale or made up).
  private func path(to ref: ElementRef) throws -> (nodes: [ElementNode], isSystem: Bool) {
    guard let latest else {
      throw CrampetError(
        code: .invalidArguments, message: "There's no screen yet", hint: "Call observe first")
    }
    guard let path = latest.path(to: ref) else {
      throw CrampetError(
        code: .invalidArguments,
        message: "\(ref) isn't on the latest screen (snapshot \(latest.generation))",
        hint: "Use a ref from the most recent screen, or call observe")
    }
    return path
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
    while true {
      // Each poll is numbered against the screen the agent saw; only the one returned is kept.
      let (snapshot, memory) = try await takeSnapshot()
      let changed = !snapshot.sameContent(as: before)
      let settled = previous.map(snapshot.sameContent(as:)) ?? false
      if (changed && settled) || clock.now >= deadline {
        try commit(snapshot, memory)
        return ActionReport(outcome: outcome, changed: changed, snapshot: snapshot)
      }
      previous = snapshot
      try await Task.sleep(for: pollInterval)
    }
  }

  /// Calls `probe` until it says it's done or `timeout` passes, every `pollInterval` at first and
  /// backing off to a second; never sleeps past the deadline. The first call is right away.
  /// Returns the last value and whether it was done.
  private func poll<Value>(
    timeout: Duration, _ probe: () async throws -> (Value, done: Bool)
  ) async throws -> (Value, done: Bool) {
    let clock = ContinuousClock()
    let deadline = clock.now + timeout
    var interval = pollInterval
    while true {
      let (value, done) = try await probe()
      let now = clock.now
      if done || now >= deadline { return (value, done) }
      try await Task.sleep(for: min(interval, deadline - now))
      interval = min(interval * 2, Self.maxPollInterval)
    }
  }

  private func current() async throws -> Snapshot {
    if let latest { return latest }
    return try await takeAndCommit()
  }

  private func takeAndCommit() async throws -> Snapshot {
    let (snapshot, memory) = try await takeSnapshot()
    try commit(snapshot, memory)
    return snapshot
  }

  private func takeSnapshot() async throws -> (Snapshot, SessionRefs.Memory) {
    generation += 1
    return refs.number(try await driver.snapshot(of: appID, generation: generation))
  }

  /// Makes `snapshot` the screen refs resolve against. Refuses one older than `latest`: with calls
  /// taking turns that can't happen, so this is a backstop against handing out refs from a stale
  /// numbering.
  private func commit(_ snapshot: Snapshot, _ memory: SessionRefs.Memory) throws {
    if let latest, snapshot.generation < latest.generation {
      throw CrampetError(
        code: .internal,
        message:
          "Snapshot \(snapshot.generation) arrived after snapshot \(latest.generation) was committed"
      )
    }
    latest = snapshot
    refs.commit(memory)
  }

  // MARK: Taking turns

  /// Runs `body` once every earlier call has finished.
  private func inTurn<T: Sendable>(_ body: () async throws -> T) async throws -> T {
    try await waitForTurn()
    defer { endTurn() }
    // Cancelled while waiting, but handed the turn before the cancellation landed.
    try Task.checkCancellation()
    return try await body()
  }

  private func waitForTurn() async throws {
    guard busy else {
      busy = true
      return
    }
    let id = UUID()
    try await withTaskCancellationHandler {
      try await withCheckedThrowingContinuation { (turn: CheckedContinuation<Void, any Error>) in
        if Task.isCancelled {
          turn.resume(throwing: CancellationError())
        } else {
          self.waiting.append((id: id, turn: turn))
        }
      }
    } onCancel: {
      // `onCancel` runs off the actor; leaving the queue needs it.
      Task { await self.leaveQueue(id) }
    }
  }

  /// Hands the turn to the oldest waiting call, or frees the session.
  private func endTurn() {
    if waiting.isEmpty {
      busy = false
    } else {
      waiting.removeFirst().turn.resume()
    }
  }

  private func leaveQueue(_ id: UUID) {
    guard let index = waiting.firstIndex(where: { $0.id == id }) else { return }
    waiting.remove(at: index).turn.resume(throwing: CancellationError())
  }
}
