import CrampetPrimitives
import Foundation

/// One app on one device, as agents and the runner see it: snapshots with refs, and actions on
/// elements of the latest snapshot (docs/device-layer/interfaces.md §1).
///
/// - Refs belong to the session (`SessionRefs`) and are never reused, so a stale ref is rejected
///   rather than mistaken for another element.
/// - Actions go by identity (an `ElementQuery` the driver re-finds), never by coordinates from a
///   snapshot, then wait for the screen to settle and report whether it changed: for input, in
///   what it shows, as a layout that only moves isn't the app answering (#149).
/// - Calls run one at a time, in arrival order, so overlapping requests (a concurrent MCP batch, a
///   UI preview) can't interleave snapshots and refs. A queued action resolves its ref against the
///   screen at its turn; cancelling a waiting call removes it from the queue.
public actor DeviceSession {
  /// Refuses an action by throwing, given the element it would act on.
  public typealias ElementCheck = @Sendable (ElementNode) throws -> Void
  public typealias AlertCheck = @Sendable (DeviceAlert) throws -> Void

  /// What an action did, and the screen after it.
  public struct ActionReport: Sendable {
    public let outcome: ActionOutcome?
    /// Whether the settled screen differs from the one the action started from. For input (taps,
    /// typing), in what it shows, frames and the keyboard's keys aside: a keyboard coming back moves
    /// the layout under a tap the app ignored (#149). For scrolls, alerts and the keyboard, in
    /// anything.
    public let changed: Bool
    /// The screen the action ended on (settled, unless it asked to `Settling.firstChange`); also
    /// the session's latest snapshot.
    public let snapshot: Snapshot
    /// The screen the action started from, which its ref was resolved on: what a trace records
    /// the target on, since a queued call's screen is only known at its turn.
    public let before: Snapshot
  }

  /// When an action ends.
  public enum Settling: Sendable {
    /// Once the screen differs from the one before and two snapshots in a row agree (D9): what an
    /// agent reads.
    case quiet
    /// On the first snapshot that differs, or at the timeout. For the deterministic runner, which
    /// waits for its next target to hold still rather than for the whole screen (#245): a screen
    /// that never goes quiet (a spinner, a carousel) costs nothing. The snapshot is committed
    /// unsettled, so it can start but never complete a target's confirmation.
    case firstChange
  }

  /// The latest snapshot and what is known of it.
  public struct Committed: Sendable {
    public let snapshot: Snapshot
    /// Whether it was committed with the screen quiet (or by a snapshot or a wait, which commit
    /// whatever they see): `false` for the end of a `Settling.firstChange` action, until the next
    /// commit.
    public let isSettled: Bool
    /// Whether it was committed within the reuse window.
    public let isRecent: Bool

    /// The snapshot, when it's recent.
    public var recent: Snapshot? { isRecent ? snapshot : nil }
  }

  /// How a wait ended, and the screen it ended on.
  public struct WaitReport: Sendable {
    /// Whether the condition held; `false` means the wait timed out.
    public let held: Bool
    /// The last screen polled; also the session's latest snapshot.
    public let snapshot: Snapshot
    /// The latest snapshot when the wait began, at its turn; `nil` before the first.
    public let before: Snapshot?
  }

  /// Which way content comes into view: `down` reveals what's below, towards the end of a list.
  public enum ScrollDirection: String, Codable, Sendable, CaseIterable {
    case up, down, left, right

    var opposite: ScrollDirection {
      switch self {
      case .up: .down
      case .down: .up
      case .left: .right
      case .right: .left
      }
    }
  }

  /// A 300-point drag over this long still flings: on the fixture's list the content coasts about
  /// as far again for ~2 s, and `settle` waits for it to stop. Holding before lifting off doesn't
  /// stop the coasting with XCTest's synthesised touches (measured 2026-10-08).
  private static let swipeDuration: Duration = .milliseconds(500)

  public nonisolated let appID: String
  private let driver: any UIDriver
  private let actionTimeout: Duration
  private let settleTimeout: Duration
  private let pollInterval: Duration
  private let reuseWindow: Duration

  /// The snapshot refs are resolved against.
  public private(set) var latest: Snapshot?
  private var latestCommittedAt: ContinuousClock.Instant?
  private var latestIsSettled = true
  private var generation = 0
  private var refs = SessionRefs()
  /// Whether a call holds the session; calls waiting for it, oldest first.
  private var busy = false
  private var waiting: [(id: UUID, turn: CheckedContinuation<Void, any Error>)] = []

  /// - Parameters:
  ///   - actionTimeout: How long the driver may wait for an element to be actionable.
  ///   - settleTimeout: How long to wait for the screen to change and settle after an action.
  ///   - pollInterval: The pause between two snapshots of a wait or a settle. A snapshot takes
  ///     50–110 ms on iOS, so a shorter pause buys little.
  ///   - reuseWindow: How long `latestIfRecent` stands in for a new snapshot; zero for never.
  public init(
    appID: String, driver: some UIDriver, actionTimeout: Duration = .seconds(3),
    settleTimeout: Duration = .seconds(3), pollInterval: Duration = .milliseconds(100),
    reuseWindow: Duration = .milliseconds(300)
  ) {
    self.appID = appID
    self.driver = driver
    self.actionTimeout = actionTimeout
    self.settleTimeout = settleTimeout
    self.pollInterval = pollInterval
    self.reuseWindow = reuseWindow
  }

  /// Takes a snapshot and makes it the one refs resolve against.
  @discardableResult
  public func observe() async throws -> Snapshot {
    try await inTurn { try await self.takeAndCommit() }
  }

  /// `latest` with whether it's settled and recent (committed within `reuseWindow`): the screen
  /// the last action ended on, milliseconds ago, saves the step after it a snapshot. What it shows
  /// may have gone since, so it's only good for finding an element (the driver re-finds it, and
  /// refuses when it can't), never for telling that something isn't there. `nil` before the first
  /// snapshot; not recent after a launch, until the next one.
  public func latestCommitted() async throws -> Committed? {
    try await inTurn {
      guard let latest = self.latest else { return nil }
      let isRecent = self.latestCommittedAt.map { ContinuousClock.now - $0 < self.reuseWindow }
      return Committed(
        snapshot: latest, isSettled: self.latestIsSettled, isRecent: isRecent ?? false)
    }
  }

  /// - Parameter check: Refuses the tap by throwing, given the element `ref` names at the call's
  ///   turn, so the element checked is the one acted on.
  public func tap(
    _ ref: ElementRef, settling: Settling = .quiet, checking check: ElementCheck? = nil
  ) async throws -> ActionReport {
    try await inTurn { try await self.act(.tap, on: ref, settling: settling, checking: check) }
  }

  /// - Parameter check: As `tap`'s.
  public func longPress(
    _ ref: ElementRef, for duration: Duration, checking check: ElementCheck? = nil
  ) async throws -> ActionReport {
    try await inTurn { try await self.act(.longPress(duration), on: ref, checking: check) }
  }

  public func fill(_ ref: ElementRef, with text: String) async throws -> ActionReport {
    try await type(text, into: ref, replace: true)
  }

  public func type(
    _ text: String, into ref: ElementRef, replace: Bool, settling: Settling = .quiet
  ) async throws -> ActionReport {
    try await inTurn {
      try await self.act(.typeText(text, replace: replace), on: ref, settling: settling)
    }
  }

  /// Taps a point of the screen, in points. Only for a flow's explicit `point` selectors (grade
  /// F): everything else is tapped by identity.
  public func tap(at point: Point, settling: Settling = .quiet) async throws -> ActionReport {
    try await inTurn {
      let before = try await self.current()
      let outcome = try await self.driver.act(
        .tap, on: .point(point), in: self.appID, timeout: self.actionTimeout)
      return try await self.settle(
        after: before, outcome: outcome, ignoringLayout: true, settling: settling)
    }
  }

  /// The alert-style prompt showing now, the system's or the app's own; `nil` when there's none.
  public func alert() async throws -> DeviceAlert? {
    try await inTurn { try await self.driver.alert(in: self.appID, timeout: .zero) }
  }

  /// Answers the prompt showing, waiting up to `timeout` for one, then settles. `check` refuses
  /// the answer by throwing, given the prompt found in the same turn.
  ///
  /// - Throws: what `check` throws; `ALERT_NOT_FOUND` when none shows in time.
  @discardableResult
  public func handleAlert(
    _ action: DeviceAlert.Action, timeout: Duration,
    checking check: AlertCheck? = nil
  ) async throws -> ActionReport {
    try await inTurn {
      let before = try await self.current()
      if let check {
        try await self.driver.alert(in: self.appID, timeout: timeout).map(check)
      }
      // A check waited already, but the prompt it saw may still be animating in: wait long enough
      // for its buttons, and no longer, so another prompt hardly gets the unchecked answer.
      let wait = check == nil ? timeout : min(timeout, Self.checkedAlertWait)
      _ = try await self.driver.handleAlert(action, in: self.appID, timeout: wait)
      return try await self.settle(after: before, outcome: nil)
    }
  }

  @discardableResult
  public func hideKeyboard(settling: Settling = .quiet) async throws -> ActionReport {
    try await inTurn {
      let before = try await self.current()
      try await self.driver.hideKeyboard(in: self.appID)
      return try await self.settle(after: before, outcome: nil, settling: settling)
    }
  }

  /// Polls the screen until `condition` holds or `timeout` passes, every `pollInterval` and never
  /// sleeping past the deadline. The last snapshot becomes `latest` whether or not the condition
  /// held. A throwing `condition` ends the wait.
  public func waitUntil(
    timeout: Duration, _ condition: @Sendable (Snapshot) throws -> Bool
  ) async throws -> WaitReport {
    try await waitUntil(timeout: timeout, comparedWith: nil) { snapshot, _ in
      try condition(snapshot)
    }
  }

  /// `waitUntil` whose condition also gets the snapshot polled before it (`first`, for the first
  /// poll), to tell that something held still between two.
  public func waitUntil(
    timeout: Duration, comparedWith first: Snapshot?,
    _ condition: @Sendable (_ snapshot: Snapshot, _ previous: Snapshot?) throws -> Bool
  ) async throws -> WaitReport {
    try await inTurn {
      let before = self.latest
      var previous = first
      let ((snapshot, memory), held) = try await self.poll(timeout: timeout) {
        let taken = try await self.takeSnapshot()
        defer { previous = taken.0 }
        return (taken, try condition(taken.0, previous))
      }
      try self.commit(snapshot, memory)
      return WaitReport(held: held, snapshot: snapshot, before: before)
    }
  }

  /// Whether the app runs, and in the foreground.
  public func appState() async throws -> AppState {
    try await inTurn { try await self.driver.appState(of: self.appID) }
  }

  /// Polls until the app is in the foreground (a launch returns before the driver sees it).
  ///
  /// - Throws: `APP_NOT_RUNNING` when it isn't after `timeout`.
  public func waitUntilForeground(timeout: Duration) async throws {
    try await inTurn {
      // A launch happens outside the session, and `latest` shows the app from before it.
      self.latestCommittedAt = nil
      self.latestIsSettled = true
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
  /// default the largest scroll view on screen, else the screen. `changed` false means the content
  /// was already at that end. A raw swipe, not an action on an element, so a moved layout can't make
  /// it hit the wrong one.
  public func scroll(_ direction: ScrollDirection, in container: ElementRef? = nil) async throws
    -> ActionReport
  {
    try await inTurn {
      try await self.drag(direction, in: container) { $0.scrollArea(direction) }
    }
  }

  /// Swipes the way the finger moves, so `up` is a scroll `down`: the same gesture as `scroll`, for
  /// dismissing a sheet or revealing a row's actions rather than reading on. Through the middle of
  /// `container`, by default of the screen: not of a scroll view, which would scroll instead.
  public func swipe(_ direction: ScrollDirection, in container: ElementRef? = nil) async throws
    -> ActionReport
  {
    try await inTurn {
      try await self.drag(direction.opposite, in: container) { Rect(size: $0.screen) }
    }
  }

  /// One swipe through the middle of `container`, else of `area` on the latest screen, that brings
  /// in content `direction` of what's shown; then settles.
  private func drag(
    _ direction: ScrollDirection, in container: ElementRef?, defaultArea area: (Snapshot) -> Rect
  ) async throws -> ActionReport {
    let before = try await current()
    let screen = Rect(size: before.screen)
    let frame = try container.map { try element($0).frame } ?? area(before)
    guard let area = frame.intersection(screen) else {
      throw CrampetError(
        code: .invalidArguments, message: "\(container?.description ?? "It") is off screen",
        hint: "Scroll its parent first")
    }
    let (start, end) = area.swipe(direction)
    try await driver.swipe(from: start, to: end, duration: Self.swipeDuration)
    return try await settle(after: before, outcome: nil)
  }

  /// Goes back one screen: taps the navigation bar's back button of the latest screen, else presses
  /// the platform's back button, then settles.
  ///
  /// - Throws: `UNSUPPORTED` when the screen has no back button and the platform has no hardware
  ///   one (iOS).
  public func back() async throws -> ActionReport {
    try await inTurn {
      let before = try await self.current()
      if let button = before.backButton { return try await self.act(.tap, on: button.ref) }
      try await self.pressHardwareBack()
      return try await self.settle(after: before, outcome: nil, ignoringLayout: true)
    }
  }

  private func pressHardwareBack() async throws {
    do {
      try await driver.pressButton(.back)
    } catch let error as CrampetError where error.code == .unsupported {
      throw CrampetError(
        code: .unsupported, message: "This screen has no back button",
        hint: "Tap its close or cancel button, or swipe it away")
    }
  }

  /// A picture of the screen as a JPEG, `scale` (in (0, 1]) of its pixels. `check` refuses it by
  /// throwing, given a snapshot taken in the same turn, so no action lands between the two. That
  /// snapshot doesn't become `latest`, so refs stay as they were; an app that isn't running has
  /// none, and nothing of it to check.
  ///
  /// - Throws: what `check` throws; `UNSUPPORTED` when the driver can't capture the screen.
  public func screenshot(
    scale: Double, checking check: (@Sendable (Snapshot) throws -> Void)? = nil
  ) async throws -> DeviceFrame {
    try await inTurn {
      if let check {
        let snapshot: Snapshot?
        do {
          snapshot = try await driver.snapshot(of: appID, generation: generation + 1)
        } catch let error as CrampetError where error.code == .appNotRunning {
          snapshot = nil
        }
        try snapshot.map(check)
      }
      return try await driver.screenFrame(scale: scale)
    }
  }

  /// A picture of `screen` as a JPEG, while it's still the latest snapshot: `nil` once a call has
  /// committed another, so a picture is never taken as one call's when another moved the device
  /// on. `check` refuses it by throwing, given `screen` itself: no snapshot is taken for it.
  ///
  /// - Throws: what `check` throws; `UNSUPPORTED` when the driver can't capture the screen.
  public func screenshot(
    scale: Double, ifStill screen: Snapshot, checking check: @Sendable (Snapshot) throws -> Void
  ) async throws -> DeviceFrame? {
    try await inTurn {
      guard latest?.generation == screen.generation else { return nil }
      try check(screen)
      return try await driver.screenFrame(scale: scale)
    }
  }

  /// The node `ref` names in the latest snapshot.
  ///
  /// - Throws: `INVALID_ARGS` when there's no snapshot yet or `ref` isn't in it (stale or made up);
  ///   `UNSUPPORTED` for a system surface (alerts need their own tool).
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

  /// `Snapshot.path(to:)` in the latest snapshot; throws `INVALID_ARGS` when there's none yet or
  /// `ref` isn't in it.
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

  private static let checkedAlertWait = Duration.seconds(1)

  private func act(
    _ action: ElementAction, on ref: ElementRef, settling: Settling = .quiet,
    checking check: ElementCheck? = nil
  ) async throws -> ActionReport {
    let node = try element(ref)
    try check?(node)
    guard let before = latest, let query = before.query(for: node) else {
      throw CrampetError(
        code: .unsupported,
        message: "\(ref) has no identifier, label or text, so it can't be found again safely",
        hint: "Act on a labelled element instead")
    }
    let outcome = try await driver.act(
      action, on: .element(query, expectedFrame: node.frame), in: appID, timeout: actionTimeout)
    return try await settle(
      after: before, outcome: outcome, ignoringLayout: true, settling: settling)
  }

  /// Polls until the screen differs from `before` (in what it shows alone, `ignoringLayout`) and
  /// two snapshots in a row agree, or until `settleTimeout`; the last snapshot becomes `latest`.
  /// With `Settling.firstChange` it ends on the first full snapshot that differs, or at the
  /// timeout, and commits it unsettled.
  ///
  /// The first poll skips the system surfaces (20–50 ms of a snapshot on iOS): it can't be
  /// committed, as nothing came before it to agree with. Every later one has them, so `latest`
  /// always does (prompts are found on it). The second agrees with the first on the app's tree
  /// alone, which stands only while the system surfaces are as they were in `before`; when they
  /// changed, a third has to confirm them.
  private func settle(
    after before: Snapshot, outcome: ActionOutcome?, ignoringLayout: Bool = false,
    settling: Settling = .quiet
  ) async throws -> ActionReport {
    let clock = ContinuousClock()
    let deadline = clock.now + settleTimeout
    if settling == .firstChange {
      while true {
        // Always with the system surfaces: it's committed as soon as it differs.
        let (snapshot, memory) = try await takeSnapshot()
        let changed = !snapshot.sameContent(as: before, ignoringLayout: ignoringLayout)
        let timedOut = clock.now >= deadline
        if changed || timedOut {
          try commit(snapshot, memory, settled: false)
          return ActionReport(
            outcome: outcome, changed: changed, snapshot: snapshot, before: before)
        }
        try await Task.sleep(for: min(pollInterval, deadline - clock.now))
      }
    }
    var previous: (snapshot: Snapshot, isFull: Bool)?
    while true {
      let isFull = previous != nil || clock.now >= deadline
      // Each poll is numbered against the screen the agent saw; only the one returned is kept.
      let (snapshot, memory) = try await takeSnapshot(includingSystemSurfaces: isFull)
      let timedOut = clock.now >= deadline
      if isFull {
        let changed = !snapshot.sameContent(as: before, ignoringLayout: ignoringLayout)
        let settled =
          if let previous, previous.isFull {
            snapshot.sameContent(as: previous.snapshot)
          } else if let previous {
            snapshot.root.sameContent(as: previous.snapshot.root)
              && snapshot.sameSystemSurfaces(as: before)
          } else {
            false
          }
        if (changed && settled) || timedOut {
          try commit(snapshot, memory)
          return ActionReport(
            outcome: outcome, changed: changed, snapshot: snapshot, before: before)
        }
      }
      previous = (snapshot, isFull)
      // A first poll that ran into the deadline is followed at once by the one to commit.
      if !timedOut { try await Task.sleep(for: pollInterval) }
    }
  }

  /// Calls `probe` until it says it's done or `timeout` passes, every `pollInterval`; never sleeps
  /// past the deadline. The first call is right away. Returns the last value and whether it was
  /// done.
  ///
  /// The interval doesn't back off: doubling it to a second made a wait end up to a second after
  /// its condition held (steps ended at 2.2 s and 3.3 s in recorded runs, measured 2026-11-12).
  private func poll<Value>(
    timeout: Duration, _ probe: () async throws -> (Value, done: Bool)
  ) async throws -> (Value, done: Bool) {
    let clock = ContinuousClock()
    let deadline = clock.now + timeout
    while true {
      let (value, done) = try await probe()
      let now = clock.now
      if done || now >= deadline { return (value, done) }
      try await Task.sleep(for: min(pollInterval, deadline - now))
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

  private func takeSnapshot(includingSystemSurfaces: Bool = true) async throws
    -> (Snapshot, SessionRefs.Memory)
  {
    generation += 1
    return refs.number(
      try await driver.snapshot(
        of: appID, generation: generation, includingSystemSurfaces: includingSystemSurfaces))
  }

  /// Makes `snapshot`, taken with its system surfaces, the screen refs resolve against. Refuses one
  /// older than `latest`: with calls taking turns that can't happen, so this is a backstop against
  /// handing out refs from a stale numbering.
  private func commit(
    _ snapshot: Snapshot, _ memory: SessionRefs.Memory, settled: Bool = true
  ) throws {
    if let latest, snapshot.generation < latest.generation {
      throw CrampetError(
        code: .internal,
        message:
          "Snapshot \(snapshot.generation) arrived after snapshot \(latest.generation) was committed"
      )
    }
    latest = snapshot
    latestCommittedAt = .now
    latestIsSettled = settled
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
