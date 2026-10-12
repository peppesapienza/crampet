import CrampetDevice
import CrampetFlows
import CrampetPrimitives
import Foundation

/// One `Runner.run`: works through the steps, records their results and gathers the evidence of
/// where it stopped. Used by one task at a time.
final class FlowExecution {
  /// Where and why a run stopped.
  struct Stop {
    let path: StepPath
    let flowID: FlowID
    let intent: String
    let error: CrampetError

    /// `failed` when the app wasn't as the flow expects; `error` when the run couldn't go on.
    var status: RunResult.Status {
      path == .preconditions || !error.code.isAboutTheApp ? .error : .failed
    }
  }

  private let runner: Runner
  private let session: DeviceSession
  private let events: @Sendable (RunEvent) -> Void
  private let clock = ContinuousClock()
  /// For crash reports: only those written during this run count.
  private let startedAt = Date.now
  private(set) var steps: [StepResult] = []
  /// The secrets typed or passed to the app so far, by value, so evidence can be redacted
  /// (boundary 7).
  private var secrets: [String: String] = [:]

  /// How many known interruptions one step may answer before the prompt counts as in the way.
  private static let maxInterruptions = 5

  init(runner: Runner, session: DeviceSession, events: @escaping @Sendable (RunEvent) -> Void) {
    self.runner = runner
    self.session = session
    self.events = events
  }

  private var appID: String { runner.app.appID }
  private var configuration: Runner.Configuration { runner.configuration }

  // MARK: Flows

  /// Runs `flow`, called from the step at `caller` (`.preconditions` for the top-level flow).
  /// Returns where it stopped, or `nil` when every step passed.
  func run(
    _ flow: Flow, at caller: StepPath, variables: Variables, callers: [FlowID] = []
  ) async throws -> Stop? {
    do {
      try await prepare(
        flow.preconditions, variables: variables, isTopLevel: caller == .preconditions)
    } catch {
      return Stop(path: caller, flowID: flow.id, intent: flow.intent, error: try wrapped(error))
    }
    let matcher = SelectorMatcher { try variables.value($0) }
    let callers = callers + [flow.id]
    for step in flow.steps {
      try Task.checkCancellation()
      let path = caller.appending(step.id)
      events(.stepStarted(path, flowID: flow.id, intent: step.intent))
      let start = clock.now
      var warnings: [StepResult.Warning] = []
      do {
        let context = StepContext(
          path: path, variables: variables, matcher: matcher, callers: callers,
          timeout: step.timeout ?? configuration.defaultTimeout)
        if let stop = try await perform(step.action, context, warnings: &warnings) {
          await record(path, of: flow, .failed, since: start, error: stop.error, evidence: false)
          return stop
        }
        // A called flow's steps have their own evidence.
        let calls = if case .runFlow = step.action { true } else { false }
        await record(path, of: flow, .passed, since: start, warnings: warnings, evidence: !calls)
      } catch {
        let error = try wrapped(error)
        if step.isOptional, error.code == .targetNotFound {
          await record(path, of: flow, .skipped, since: start, warnings: warnings, error: error)
          continue
        }
        await record(path, of: flow, .failed, since: start, warnings: warnings, error: error)
        return Stop(path: path, flowID: flow.id, intent: step.intent, error: error)
      }
    }
    return nil
  }

  /// The evidence of where the run stopped. Best effort: whatever can't be had is `nil`.
  func divergence(at stop: Stop) async -> Divergence {
    // A separate process from the driver's: it needn't wait for the snapshot.
    let (lifecycle, device) = (runner.lifecycle, runner.device)
    async let screenshot = try? lifecycle.screenshot(on: device)
    let latest = await session.latest
    let snapshot = (try? await session.observe()) ?? latest
    let appState = try? await runner.driver.appState(of: appID)
    let crash = appState == .notRunning ? await crashReport() : nil
    return await Divergence(
      path: stop.path, flowID: stop.flowID, intent: stop.intent, error: stop.error,
      snapshot: snapshot?.redacting(secrets), screenshot: screenshot, appState: appState,
      crash: crash)
  }

  /// `template` with its variables replaced, remembering the secrets it used.
  private func resolve(_ template: Template, _ variables: Variables) async throws -> String {
    let secrets = try await variables.secrets(in: template)
    for (name, value) in secrets where !value.isEmpty { self.secrets[value] = name }
    return try variables.resolve(template, secrets: secrets)
  }

  private func record(
    _ path: StepPath, of flow: Flow, _ status: StepResult.Status,
    since start: ContinuousClock.Instant,
    warnings: [StepResult.Warning] = [], error: CrampetError? = nil, evidence: Bool = true
  ) async {
    let snapshot = evidence ? await session.latest?.redacting(secrets) : nil
    let screenshot =
      evidence && status != .failed && configuration.screenshots == .everyStep
      ? try? await runner.lifecycle.screenshot(on: runner.device) : nil
    let result = StepResult(
      path: path, flowID: flow.id, status: status, duration: clock.now - start,
      warnings: warnings, error: error, snapshot: snapshot, screenshot: screenshot)
    steps.append(result)
    events(.stepFinished(result))
  }

  /// The app's crash report from this run. The platform writes it a few seconds after the crash,
  /// so this asks for up to 8 s.
  private func crashReport() async -> CrashReport? {
    for attempt in 0..<9 {
      if attempt > 0 { try? await Task.sleep(for: .seconds(1)) }
      let reports = try? await runner.lifecycle.crashReports(
        appID: appID, on: runner.device, since: startedAt)
      if let report = reports?.last { return report }
    }
    return nil
  }

  // MARK: Steps

  /// What a step needs besides its action.
  private struct StepContext {
    let path: StepPath
    let variables: Variables
    let matcher: SelectorMatcher
    /// The flows on the way here, outermost first, for catching a flow that calls itself.
    let callers: [FlowID]
    let timeout: Duration
  }

  /// Does what `action` says. Returns where a called flow stopped, if it did.
  private func perform(
    _ action: Step.Action, _ context: StepContext, warnings: inout [StepResult.Warning]
  ) async throws -> Stop? {
    let (matcher, timeout) = (context.matcher, context.timeout)
    switch action {
    case .launchApp(let launch):
      if launch.clearState { try await reinstall() }
      try await self.launch(launch, variables: context.variables)
    case .tapOn(let target):
      let changed =
        if let point = target.selector.point {
          try await session.tap(at: point.onScreen(screen())).changed
        } else {
          try await act(on: target, matcher, timeout: timeout, warnings: &warnings) {
            try await self.session.tap($0)
          }
        }
      if !changed { warnings.append(.noEffect) }
    case .inputText(let input):
      let text = try await resolve(input.text, context.variables)
      let replace = input.mode == .replace
      let changed =
        if let target = input.target {
          try await act(on: target, matcher, timeout: timeout, warnings: &warnings) {
            try await self.session.type(text, into: $0, replace: replace)
          }
        } else {
          try await session.type(text, into: focusedField(), replace: replace).changed
        }
      if !changed { warnings.append(.noEffect) }
    case .hideKeyboard:
      try await session.hideKeyboard()
    case .scrollUntilVisible(let scroll):
      try await scrollUntilVisible(scroll, matcher, warnings: &warnings)
    case .waitFor(let wait) where wait.state == .visible:
      _ = try await find(
        Step.Target(wait.selector), matcher, onScreen: true, timeout: timeout, warnings: &warnings)
    case .waitFor(let wait):
      try await waitUntilGone(wait.selector, matcher, timeout: timeout)
    case .assertVisible(let selector):
      _ = try await find(
        Step.Target(selector), matcher, onScreen: true, timeout: timeout, warnings: &warnings)
    case .assertNotVisible(let selector):
      try await waitUntilGone(selector, matcher, timeout: timeout)
    case .assertText(let assertion):
      try await assertText(assertion, matcher, timeout: timeout)
    case .handleAlert(let response):
      try await session.handleAlert(DeviceAlert.Action(response), timeout: timeout)
    case .runFlow(let call):
      return try await runCalled(call, context)
    }
    return nil
  }

  /// Waits until `target` matches exactly one element (on screen, when `onScreen`; D27) that no
  /// prompt covers, answering known interruptions meanwhile (D15). A prompt's elements still show
  /// in the app's tree under a system prompt, so one that covers the target counts as the target
  /// not being there yet. A fallback match is recorded as drift. Returns the element and the
  /// screen it was found on, the session's latest.
  private func find(
    _ target: Step.Target, _ matcher: SelectorMatcher, onScreen: Bool = false,
    timeout: Duration, warnings: inout [StepResult.Warning]
  ) async throws -> (node: ElementNode, snapshot: Snapshot) {
    let deadline = clock.now + timeout
    var interruptions = 0
    while true {
      let remaining = max(deadline - clock.now, .zero)
      let report = try await session.waitUntil(timeout: remaining) { snapshot in
        let (match, _) = try matcher.match(target, in: snapshot)
        return match.shown(onScreen: onScreen, in: snapshot).isOne || snapshot.showsPrompt
      }
      let (node, shown) = try locate(
        target, matcher, onScreen: onScreen, in: report.snapshot, warnings: &warnings)
      if let node { return (node, report.snapshot) }
      if report.snapshot.showsPrompt, interruptions < Self.maxInterruptions {
        interruptions += 1
        try await answerInterruption(warnings: &warnings)
        continue
      }
      throw shown.miss(target.selector, onScreen: onScreen, after: timeout)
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

  /// Finds `target` and does `action` on it, all within `timeout`, and returns whether the screen
  /// changed:
  /// - When the driver refuses (the element moved, went or is covered: the screen changed after it
  ///   was found), it finds the element again and retries (docs/05-device-layer.md §1.1, step 4).
  /// - When a known interruption showed up during the action, it answers it (D15). If the screen
  ///   is then just as it was before, the prompt swallowed the action, so it's done again; an
  ///   action that changed anything is never repeated.
  private func act(
    on target: Step.Target, _ matcher: SelectorMatcher, timeout: Duration,
    warnings: inout [StepResult.Warning],
    _ action: (ElementRef) async throws -> DeviceSession.ActionReport
  ) async throws -> Bool {
    let deadline = clock.now + timeout
    while true {
      let (node, before) = try await find(
        target, matcher, timeout: max(deadline - clock.now, .zero), warnings: &warnings)
      let report: DeviceSession.ActionReport
      do {
        report = try await action(node.ref)
      } catch let error as CrampetError where error.code.isRefusal && clock.now < deadline {
        continue
      }
      guard report.snapshot.showsPrompt, let after = try await answerIfKnown(warnings: &warnings)
      else { return report.changed }
      let unchanged = after.sameContent(as: before)
      if unchanged, clock.now < deadline { continue }
      return !unchanged
    }
  }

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
  /// - Throws: `TARGET_NOT_FOUND` when it's any other prompt: it's in the way of the step, and the
  ///   runner never guesses an answer (D15).
  @discardableResult
  private func answerInterruption(warnings: inout [StepResult.Warning]) async throws -> Snapshot? {
    guard let alert = try await session.alert() else { return nil }
    guard let after = try await answer(alert, warnings: &warnings) else {
      throw CrampetError(
        code: .targetNotFound,
        message: "A prompt is in the way: \(alert.title.map { "\"\($0)\"" } ?? "untitled") "
          + "with buttons \(alert.buttons.map { "\"\($0)\"" }.joined(separator: ", "))",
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
    warnings.append(.interruption(alert, pressed: interruption.press))
    return report.snapshot
  }

  /// Waits until no element matching `selector` is on screen (D27).
  private func waitUntilGone(
    _ selector: ElementSelector, _ matcher: SelectorMatcher, timeout: Duration
  ) async throws {
    let report = try await session.waitUntil(timeout: timeout) { snapshot in
      try matcher.match(selector, in: snapshot).shown(onScreen: true, in: snapshot) == .none
    }
    guard report.held else {
      throw CrampetError(
        code: .assertionFailed, message: "\(selector) is still on screen after \(timeout)")
    }
  }

  private func assertText(
    _ assertion: Step.AssertText, _ matcher: SelectorMatcher, timeout: Duration
  ) async throws {
    let report = try await session.waitUntil(timeout: timeout) { snapshot in
      let match = try matcher.match(assertion.selector, in: snapshot)
      guard case .one(let node) = match.shown(onScreen: true, in: snapshot) else { return false }
      return try matcher.accepts(node.shownText, assertion.expected)
    }
    guard !report.held else { return }
    let match = try matcher.match(assertion.selector, in: report.snapshot)
      .shown(onScreen: true, in: report.snapshot)
    guard case .one(let node) = match else {
      throw match.miss(assertion.selector, onScreen: true, after: timeout)
    }
    throw CrampetError(
      code: .assertionFailed,
      message: "\(assertion.selector) shows \(node.shownText.map { "\"\($0)\"" } ?? "no text"), "
        + "not \(assertion.expected) (after \(timeout))")
  }

  /// Scrolls until `scroll`'s target is on screen (D27), at most `maxScrolls` times; stops early
  /// when a scroll moves nothing, as the content is at its end.
  private func scrollUntilVisible(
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
        throw CrampetError(
          code: .targetNotFound,
          message: "\(scroll.target.selector) isn't on screen, and scrolling \(scroll.direction) "
            + "reached the end after \(scrolls) scroll\(scrolls == 1 ? "" : "s")")
      }
      snapshot = report.snapshot
    }
  }

  private func runCalled(_ call: Step.RunFlow, _ context: StepContext) async throws -> Stop? {
    guard !context.callers.contains(call.ref) else {
      let chain = (context.callers + [call.ref]).map(\.rawValue).joined(separator: " → ")
      throw CrampetError(code: .flowInvalid, message: "Flows call each other in a loop: \(chain)")
    }
    let flow = try await runner.flows.flow(call.ref)
    let values = try call.vars.mapValues { try $0.resolved(context.variables.value) }
    return try await run(
      flow, at: context.path, variables: context.variables.overriding(values),
      callers: context.callers)
  }

  // MARK: The app

  /// Sets up the device as a flow needs: the OS's own prompts prevented or shown (D28); with
  /// `clearState`, a fresh install; then permissions, then the launch (D25 for called flows).
  /// A top-level flow that doesn't say prevents the prompts; a called flow that doesn't say keeps
  /// its caller's choice.
  private func prepare(
    _ preconditions: Flow.Preconditions, variables: Variables, isTopLevel: Bool
  ) async throws {
    if let prompts = preconditions.systemPrompts ?? (isTopLevel ? .prevent : nil) {
      try await runner.lifecycle.prepare(
        runner.device, settings: DeviceSettings(preventsSystemPrompts: prompts == .prevent))
    }
    if preconditions.launchApp?.clearState == true { try await reinstall() }
    for (permission, state) in preconditions.permissions.sorted(by: {
      $0.key.rawValue < $1.key.rawValue
    }) {
      try await runner.lifecycle.setPermission(
        permission, state, appID: appID, on: runner.device)
    }
    if let launch = preconditions.launchApp { try await self.launch(launch, variables: variables) }
  }

  /// Launches the app (relaunching it if it's running) and waits for it to be in the foreground.
  private func launch(_ launch: AppLaunch, variables: Variables) async throws {
    var arguments: [String] = []
    for argument in launch.arguments { arguments.append(try await resolve(argument, variables)) }
    var environment: [String: String] = [:]
    for (name, value) in launch.environment {
      environment[name] = try await resolve(value, variables)
    }
    try await runner.lifecycle.launch(
      appID, on: runner.device, arguments: arguments, environment: environment)

    let deadline = clock.now + configuration.defaultTimeout
    while try await runner.driver.appState(of: appID) != .foreground {
      guard clock.now < deadline else {
        throw CrampetError(
          code: .appNotRunning,
          message: "\(appID) wasn't in the foreground \(configuration.defaultTimeout) after launch")
      }
      try await Task.sleep(for: .milliseconds(100))
    }
  }

  /// Uninstalls and installs the app again: its data, settings and permissions start fresh.
  private func reinstall() async throws {
    try await runner.lifecycle.uninstall(appID, on: runner.device)
    try await runner.lifecycle.install(runner.app.build, on: runner.device)
  }

  private func screen() async throws -> Size {
    if let latest = await session.latest {
      latest.screen
    } else {
      try await session.observe().screen
    }
  }

  /// The field that has keyboard focus, for `inputText` without a selector.
  private func focusedField() async throws -> ElementRef {
    let snapshot = try await session.observe()
    guard let field = snapshot.root.preOrder.first(where: { $0.traits.contains(.focused) }) else {
      throw CrampetError(
        code: .notFocused, message: "No field has keyboard focus",
        hint: "Give inputText a selector, or tap the field in an earlier step")
    }
    return field.ref
  }

  /// `error` as a `CrampetError`; cancellation passes through.
  private func wrapped(_ error: any Error) throws -> CrampetError {
    if error is CancellationError { throw error }
    try Task.checkCancellation()
    return error as? CrampetError
      ?? CrampetError(code: .internal, message: String(describing: error))
  }
}

// MARK: - Helpers

extension CrampetError.Code {
  /// The driver refused to act because the screen changed after the element was found
  /// (docs/05-device-layer.md §1.1, step 4): finding it again may succeed.
  fileprivate var isRefusal: Bool {
    [.targetNotFound, .targetAmbiguous, .targetMoved, .targetNotHittable].contains(self)
  }

  /// Whether it says the app isn't as a step expects, rather than that the run couldn't go on.
  fileprivate var isAboutTheApp: Bool {
    isRefusal
      || [
        .selectorNotFound, .ambiguousSelector, .appNotRunning, .notFocused, .keyboardNotReady,
        .alertNotFound, .timeout, .assertionFailed,
      ].contains(self)
  }
}

extension SelectorMatcher.Match {
  fileprivate var isOne: Bool {
    if case .one = self { true } else { false }
  }

  /// The matches a user could see: on screen when `onScreen` (D27), otherwise all of them.
  fileprivate func shown(onScreen: Bool, in snapshot: Snapshot) -> Self {
    guard onScreen else { return self }
    let screen = Rect(size: snapshot.screen)
    return Self(nodes.filter { $0.frame.intersects(screen) })
  }

  /// Why a wait for exactly one match ended without one (D14).
  fileprivate func miss(_ selector: ElementSelector, onScreen: Bool, after timeout: Duration)
    -> CrampetError
  {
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

  /// With each of `secrets` (values, by the secret's name) shown as `${secrets.NAME}`: a field
  /// shows what was typed into it unless the app masks it.
  fileprivate func redacting(_ secrets: [String: String]) -> Snapshot {
    guard !secrets.isEmpty else { return self }
    return Snapshot(
      generation: generation, appID: appID, root: root.redacting(secrets),
      system: system.map { $0.redacting(secrets) }, screen: screen, takenAt: takenAt)
  }
}

extension ElementNode {
  /// This node and its descendants with each of `secrets` (values, by the secret's name) shown
  /// as `${secrets.NAME}`.
  fileprivate func redacting(_ secrets: [String: String]) -> ElementNode {
    func redact(_ string: String?) -> String? {
      string.map { string in
        secrets.reduce(string) { $0.replacing($1.key, with: "${secrets.\($1.value)}") }
      }
    }
    return ElementNode(
      ref: ref, role: role, nativeType: nativeType, identifier: redact(identifier),
      label: redact(label), text: redact(text), value: redact(value),
      placeholder: redact(placeholder), frame: frame, traits: traits,
      children: children.map { $0.redacting(secrets) })
  }

  /// The text it shows, for `assertText`: its text, else its value (a field's contents), else
  /// its label.
  fileprivate var shownText: String? { text ?? value ?? label }
}

extension Point {
  /// A `point` selector's normalised position (0…1) on a screen of `size`, in points.
  fileprivate func onScreen(_ size: Size) -> Point {
    Point(x: x * size.width, y: y * size.height)
  }
}

extension DeviceAlert.Action {
  fileprivate init(_ response: Step.AlertResponse) {
    switch response {
    case .accept: self = .accept
    case .dismiss: self = .dismiss
    case .tap(let label): self = .tapButton(label)
    }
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
