import CrampetDevice
import CrampetFlows
import CrampetPrimitives

extension FlowExecution {
  struct StepContext {
    let path: StepPath
    let variables: Variables
    let matcher: SelectorMatcher
    /// The flows on the way here, outermost first, for catching a flow that calls itself.
    let callers: [FlowID]
    let timeout: Duration
  }

  /// Does what `action` says. Returns where a called flow stopped, if it did.
  func perform(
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
          try await session.tap(
            at: point.onScreen(screen(within: timeout)), settling: .firstChange
          ).changed
        } else {
          try await act(on: target, matcher, timeout: timeout, warnings: &warnings) {
            try await self.session.tap($0, settling: .firstChange)
          }
        }
      if !changed { warnings.append(.noEffect) }
    case .inputText(let input):
      let text = try await resolve(input.text, context.variables)
      let replace = input.mode == .replace
      let changed =
        if let target = input.target {
          try await act(on: target, matcher, timeout: timeout, warnings: &warnings) {
            try await self.session.type(
              text, into: $0, replace: replace, settling: .firstChange)
          }
        } else {
          try await session.type(
            text, into: focusedField(within: timeout), replace: replace, settling: .firstChange
          ).changed
        }
      if !changed { warnings.append(.noEffect) }
    case .hideKeyboard:
      try await session.hideKeyboard(settling: .firstChange)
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

  /// Waits until no element matching `selector` is on screen (D27).
  private func waitUntilGone(
    _ selector: ElementSelector, _ matcher: SelectorMatcher, timeout: Duration
  ) async throws {
    let report = try await waitUntilSteady(timeout: timeout) { snapshot in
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
    let report = try await waitUntilSteady(timeout: timeout) { snapshot in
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
      message: """
        \(assertion.selector) shows \(node.shownText.map { "\"\($0)\"" } ?? "no text"), \
        not \(assertion.expected) (after \(timeout))
        """)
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
