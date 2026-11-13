import CrampetDevice
import CrampetFlows
import CrampetPrimitives

extension FlowExecution {
  /// How many known interruptions one step may answer before the prompt counts as in the way.
  private static let maxInterruptions = 5

  /// Waits until `target` matches exactly one element (on screen, when `onScreen`; D27) that no
  /// prompt covers, answering known interruptions meanwhile (D15). A prompt's elements still show in
  /// the app's tree, so one covering the target counts as the target not being there yet. A fallback
  /// match is recorded as drift. Returns the element and the screen it was found on.
  ///
  /// `reusingLatest` looks first at the screen the session committed a moment ago (the last
  /// action's), which saves a snapshot per step. Only a match on it counts, and `reused` says so:
  /// the element may have gone since, so the driver may refuse an action on it. Anything else is
  /// looked for on new snapshots.
  ///
  /// When the latest screen was committed before it was quiet (`Settling.firstChange`), the target
  /// must hold the same frame on two snapshots in a row, that screen counting as the first only
  /// while it's recent, so neither an action nor an assertion lands on an element of the outgoing
  /// screen mid-transition (#245). A screen committed settled needs one sighting.
  func find(
    _ target: Step.Target, _ matcher: SelectorMatcher, onScreen: Bool = false,
    reusingLatest: Bool = true, timeout: Duration,
    warnings: inout [StepResult.Warning]
  ) async throws -> (node: ElementNode, snapshot: Snapshot, reused: Bool) {
    let committed = try await session.latestCommitted()
    var mustHoldStill = committed?.isSettled == false
    var firstSighting: Snapshot?
    if reusingLatest, let recent = committed?.recent {
      let (node, _) = try locate(
        target, matcher, onScreen: onScreen, in: recent, warnings: &warnings)
      if let node {
        if !mustHoldStill { return (node, recent, true) }
        firstSighting = recent
      }
    }
    let deadline = clock.now + timeout
    var interruptions = 0
    while true {
      let remaining = max(deadline - clock.now, .zero)
      let confirms = mustHoldStill
      let report = try await session.waitUntil(timeout: remaining, comparedWith: firstSighting) {
        snapshot, previous in
        guard let found = try snapshot.shownTarget(target, matcher, onScreen: onScreen) else {
          return snapshot.showsPrompt
        }
        guard confirms else { return true }
        return try previous?.shownTarget(target, matcher, onScreen: onScreen)?.frame == found.frame
      }
      let (node, shown) = try locate(
        target, matcher, onScreen: onScreen, in: report.snapshot, warnings: &warnings)
      if let node {
        guard report.held || !confirms else {
          throw CrampetError(
            code: .targetNotFound,
            message: "\(target.selector) matched, but kept moving for \(timeout)",
            hint: "The screen never settled long enough to rely on where it is")
        }
        return (node, report.snapshot, false)
      }
      // Whatever was committed before is settled by now: an answered prompt needs one sighting.
      (mustHoldStill, firstSighting) = (false, nil)
      if report.snapshot.showsPrompt, interruptions < Self.maxInterruptions {
        interruptions += 1
        try await answerInterruption(warnings: &warnings)
        continue
      }
      throw shown.miss(target.selector, onScreen: onScreen, after: timeout)
    }
  }

  /// Finds `target` and does `action` on it within `timeout`, and returns whether the screen changed.
  /// - When the driver refuses (the element moved, went or is covered since it was found), it finds
  ///   the element again on a new snapshot and retries; past the timeout too when the element came
  ///   from a reused snapshot, whose age is no fault of the app's.
  /// - When a known interruption showed up during the action, it answers it (D15). If the screen is
  ///   then as it was before, the prompt swallowed the action, so it's done again; an action that
  ///   changed anything is never repeated.
  func act(
    on target: Step.Target, _ matcher: SelectorMatcher, timeout: Duration,
    warnings: inout [StepResult.Warning],
    _ action: (ElementRef) async throws -> DeviceSession.ActionReport
  ) async throws -> Bool {
    let deadline = clock.now + timeout
    var wasRefused = false
    while true {
      let (node, before, reused) = try await find(
        target, matcher, reusingLatest: !wasRefused, timeout: max(deadline - clock.now, .zero),
        warnings: &warnings)
      let report: DeviceSession.ActionReport
      do {
        report = try await action(node.ref)
      } catch let error as CrampetError
        where error.code.isRefusal && (reused || clock.now < deadline)
      {
        wasRefused = true
        continue
      }
      guard report.snapshot.showsPrompt, let after = try await answerIfKnown(warnings: &warnings)
      else { return report.changed }
      let unchanged = after.sameContent(as: before)
      if unchanged, clock.now < deadline { continue }
      return !unchanged
    }
  }

  /// Scrolls until `scroll`'s target is on screen (D27), at most `maxScrolls` times; stops early
  /// when a scroll moves nothing, as the content is at its end.
  func scrollUntilVisible(
    _ scroll: Step.ScrollUntilVisible, _ matcher: SelectorMatcher,
    warnings: inout [StepResult.Warning]
  ) async throws {
    var snapshot = try await session.observe()
    var (scrolls, interruptions) = (0, 0)
    while true {
      let (node, shown) = try locate(
        scroll.target, matcher, onScreen: true, in: snapshot, warnings: &warnings)
      if node != nil { return }
      if snapshot.showsPrompt, interruptions < Self.maxInterruptions {
        interruptions += 1
        snapshot =
          if let after = try await answerInterruption(warnings: &warnings) {
            after
          } else {
            try await session.observe()
          }
        continue
      }
      guard scrolls < scroll.maxScrolls else {
        throw shown.miss(scroll.target.selector, onScreen: true, afterScrolls: scrolls)
      }
      let report = try await session.scroll(DeviceSession.ScrollDirection(scroll.direction))
      scrolls += 1
      guard report.changed else {
        if case .ambiguous = shown {
          throw shown.miss(scroll.target.selector, onScreen: true, afterScrolls: scrolls)
        }
        throw CrampetError(
          code: .targetNotFound,
          message: """
            \(scroll.target.selector) isn't on screen, and scrolling \(scroll.direction) \
            reached the end after \(scrolls) scroll\(scrolls == 1 ? "" : "s")
            """)
      }
      snapshot = report.snapshot
    }
  }

  /// The one element `target` shows in `snapshot` (on screen, when `onScreen`; D27), unless a
  /// prompt covers it, with what it showed for the error when there's none. A fallback match is
  /// recorded as drift.
  private func locate(
    _ target: Step.Target, _ matcher: SelectorMatcher, onScreen: Bool, in snapshot: Snapshot,
    warnings: inout [StepResult.Warning]
  ) throws -> (node: ElementNode?, shown: SelectorMatcher.Match) {
    let (match, source) = try matcher.match(target, in: snapshot)
    let shown = match.shown(onScreen: onScreen, in: snapshot)
    guard case .one(let node) = shown, !snapshot.prompt(covers: node) else { return (nil, shown) }
    if case .fallback(let index) = source, !warnings.contains(.selectorDrift(fallback: index)) {
      warnings.append(.selectorDrift(fallback: index))
    }
    return (node, shown)
  }

  // MARK: Interruptions

  /// Answers the prompt showing when it's a known interruption; returns the screen after, or `nil`
  /// when it didn't. Any other prompt is left alone: after an action it may well be the journey's
  /// next screen.
  private func answerIfKnown(warnings: inout [StepResult.Warning]) async throws -> Snapshot? {
    guard !configuration.interruptions.isEmpty, let alert = try await session.alert() else {
      return nil
    }
    return try await answer(alert, warnings: &warnings)
  }

  /// Answers the prompt showing when it's a known interruption; returns the screen after, or `nil`
  /// when the prompt was gone already and the caller should look again.
  ///
  /// - Throws: `TARGET_NOT_FOUND` for any other prompt: it's in the way, and the runner never guesses
  ///   an answer (D15).
  @discardableResult
  private func answerInterruption(warnings: inout [StepResult.Warning]) async throws -> Snapshot? {
    guard let alert = try await session.alert() else { return nil }
    guard let after = try await answer(alert, warnings: &warnings) else {
      throw CrampetError(
        code: .targetNotFound,
        message: """
          A prompt is in the way: \(alert.title.map { "\"\($0)\"" } ?? "untitled") \
          with buttons \(alert.buttons.map { "\"\($0)\"" }.joined(separator: ", "))
          """,
        hint: "Answer it with a handleAlert step, or list it under interruptions in crampet.yaml")
    }
    return after
  }

  /// Answers `alert` when it's a known interruption, and records it; returns the screen after, or
  /// `nil` when it isn't one.
  private func answer(_ alert: DeviceAlert, warnings: inout [StepResult.Warning]) async throws
    -> Snapshot?
  {
    guard let interruption = configuration.interruptions.first(where: { $0.matches(alert) }) else {
      return nil
    }
    let report = try await session.handleAlert(.tapButton(interruption.press), timeout: .seconds(2))
    warnings.append(.interruption(alert: alert, pressed: interruption.press))
    return report.snapshot
  }
}

extension SelectorMatcher.Match {
  fileprivate var isOne: Bool {
    if case .one = self { true } else { false }
  }

  /// The matches a user could see: on screen when `onScreen` (D27), otherwise all of them.
  func shown(onScreen: Bool, in snapshot: Snapshot) -> Self {
    guard onScreen else { return self }
    let screen = Rect(size: snapshot.screen)
    return Self(nodes.filter { $0.frame.intersects(screen) })
  }

  /// Why a wait for exactly one match ended without one (D14).
  func miss(_ selector: ElementSelector, onScreen: Bool, after timeout: Duration) -> CrampetError {
    miss(selector, onScreen: onScreen, when: "after \(timeout)")
  }

  fileprivate func miss(_ selector: ElementSelector, onScreen: Bool, afterScrolls scrolls: Int)
    -> CrampetError
  {
    miss(selector, onScreen: onScreen, when: "after \(scrolls) scroll\(scrolls == 1 ? "" : "s")")
  }

  private func miss(_ selector: ElementSelector, onScreen: Bool, when: String) -> CrampetError {
    let place = onScreen ? "on screen" : "in the app"
    return if case .ambiguous(let nodes) = self {
      CrampetError(
        code: .ambiguousSelector,
        message: "\(nodes.count) elements \(place) match \(selector) \(when)",
        hint: "Add keys, a relation or an index to pick one")
    } else {
      CrampetError(code: .targetNotFound, message: "Nothing \(place) matches \(selector) \(when)")
    }
  }
}

extension Snapshot {
  /// The one element `target` shows here (on screen, when `onScreen`) that no prompt covers.
  fileprivate func shownTarget(
    _ target: Step.Target, _ matcher: SelectorMatcher, onScreen: Bool
  ) throws -> ElementNode? {
    guard
      case .one(let node) = try matcher.match(target, in: self).match.shown(
        onScreen: onScreen, in: self), !prompt(covers: node)
    else { return nil }
    return node
  }

  /// Whether a prompt is showing: a system one, or an alert or sheet in the app's tree. iOS 27
  /// puts its "Save Password?" sheet in the app's tree, and the rest of the app leaves the tree
  /// while it shows (measured 2026-10-12).
  fileprivate var showsPrompt: Bool { !system.isEmpty || !appPrompts.isEmpty }

  /// Whether a prompt is over `node`: any system prompt, or one in the app's tree that `node`
  /// isn't part of.
  fileprivate func prompt(covers node: ElementNode) -> Bool {
    guard system.isEmpty else { return true }
    let prompts = appPrompts
    return !prompts.isEmpty && !prompts.contains { $0.preOrder.contains { $0.ref == node.ref } }
  }

  private var appPrompts: [ElementNode] {
    root.preOrder.filter { [.alert, .sheet].contains($0.role) }
  }
}

extension DeviceSession.ScrollDirection {
  fileprivate init(_ direction: Step.ScrollUntilVisible.Direction) {
    switch direction {
    case .up: self = .up
    case .down: self = .down
    case .left: self = .left
    case .right: self = .right
    }
  }
}
