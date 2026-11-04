import CrampetDevice
import CrampetFlows
import CrampetPrimitives

/// Turns an approved recording into a flow draft with no model (boundary 4): the Synthesiser pass
/// (#30) only refines it, as a patch (docs/06-agents.md §1). The rules are in
/// docs/03-domain-model.md, Authoring.
public struct Synthesizer: Sendable {
  /// The project's `defaults.timeoutMs`: a step whose element took more than half of it to show
  /// gets its own `timeoutMs`, twice what it took.
  public let defaultTimeout: Duration

  public init(defaultTimeout: Duration = .seconds(10)) {
    self.defaultTimeout = defaultTimeout
  }

  /// What the draft is called, and how Engine launched the app before the plan's reused flows.
  public struct Header: Hashable, Sendable {
    public let id: FlowID
    public let name: String
    public let intent: String
    public let launch: AppLaunch?

    public init(id: FlowID, name: String, intent: String, launch: AppLaunch? = nil) {
      self.id = id
      self.name = name
      self.intent = intent
      self.launch = launch
    }
  }

  /// - Parameter variables: the values of the plan's `${vars.…}` the Operator was given, by name:
  ///   text it typed that is exactly one of them is written as that variable.
  /// - Throws: `UNSUPPORTED` for a `long_press` or `swipe`, which flows can't say yet;
  ///   `INVALID_ARGS` for a target on a system surface or one no selector finds alone;
  ///   `FLOW_INVALID` when the result isn't a valid flow.
  public func draft(
    _ header: Header, plan: Plan, trace: InteractionTrace, variables: [String: String] = [:]
  ) throws -> Flow {
    // By value; of two variables with the same value, the first name in the plan.
    var names: [String: String] = [:]
    for name in plan.vars {
      if let value = variables[name], !value.isEmpty, names[value] == nil { names[value] = name }
    }
    var draft = Draft(timeout: defaultTimeout, launch: header.launch, variables: names)
    for ref in plan.reusedFlows {
      draft.append(Drafted(.runFlow(try Step.RunFlow(ref)), intent: "Run \(ref)"))
    }
    draft.startGroup()
    var finish: InteractionTrace.Finish?
    for entry in trace.entries {
      switch entry {
      case .action(let action): try draft.add(action)
      case .stepBoundary(_, let intent): draft.endGroup(intent: intent)
      case .finish(let last): finish = last
      case .note, .user: break
      }
    }
    for assertion in finish?.assertions ?? [] {
      try draft.add(assertion)
    }
    let steps = try draft.steps.enumerated().map { number, step in
      try Step(
        id: Step.ID(rawValue: "s\(number + 1)"), intent: step.intent ?? step.description,
        action: step.action, timeout: step.timeout, note: step.note)
    }
    return try Flow(
      id: header.id, name: header.name, intent: header.intent,
      preconditions: Flow.Preconditions(launchApp: header.launch), steps: steps)
  }
}

/// A step before it has an id, and an intent until its plan step is known.
private struct Drafted {
  var action: Step.Action
  /// The plan step's, or one of its own.
  var intent: String?
  /// What it does, in words, for when it has no plan step or shares one.
  let description: String
  var timeout: Duration?
  var note: String?
  /// The element of a `waitFor` that an action on it right after makes redundant: that action
  /// waits for it anyway (D14).
  var waitsFor: ElementSelector?

  init(_ action: Step.Action, intent: String? = nil, description: String = "") {
    self.action = action
    self.intent = intent
    self.description = description
  }
}

private struct Draft {
  let timeout: Duration
  let launch: AppLaunch?
  /// Variable names by value.
  let variables: [String: String]
  private(set) var steps: [Drafted] = []
  /// Where the current plan step's actions start.
  private var group = 0
  /// Scrolls not yet followed by a step on an element: that step's `scrollUntilVisible`, with the
  /// intent of the plan step they ended in, if one ended before that element.
  private var scroll: (direction: Step.ScrollUntilVisible.Direction, count: Int, intent: String?)?
  /// From a wait that left no step, for the next one: it took that long for the screen to be ready.
  private var heldTimeout: Duration?

  init(timeout: Duration, launch: AppLaunch?, variables: [String: String]) {
    self.timeout = timeout
    self.launch = launch
    self.variables = variables
  }

  mutating func append(_ step: Drafted) {
    var step = step
    step.timeout = step.timeout ?? heldTimeout
    heldTimeout = nil
    steps.append(step)
  }

  mutating func startGroup() {
    group = steps.count
  }

  /// Names the plan step's actions: one takes the intent as it is, several each say theirs.
  mutating func endGroup(intent: String) {
    let unnamed = (group..<steps.count).filter { steps[$0].intent == nil }
    for index in unnamed {
      steps[index].intent =
        unnamed.count == 1 ? intent : "\(intent): \(steps[index].description.lowercasedFirst)"
    }
    if scroll?.intent == nil { scroll?.intent = intent }
    startGroup()
  }

  mutating func add(_ action: InteractionTrace.Action) throws {
    switch action.outcome {
    case .failed, .timedOut: return
    case .changed, .unchanged: break
    }
    let name = action.target.map(\.fingerprint.name) ?? ""
    switch action.kind {
    case .tap:
      try add(on: action.target, allowingPoint: true, "Tap \(name)") { .tapOn($0) }
    case .back:
      try add(on: action.target, allowingPoint: true, "Go back") { .tapOn($0) }
    case .fill(let typed):
      let text = try Template(typed, variables: variables)
      let shown = variables[typed] == nil ? typed.quoted : "\(text)"
      try add(on: action.target, "Type \(shown) into \(name)") {
        .inputText(Step.InputText(into: $0, text: text))
      }
    case .fillSecret(let secret):
      let text = try Template("${secrets.\(secret)}")
      try add(on: action.target, "Type \(text) into \(name)") {
        .inputText(Step.InputText(into: $0, text: text))
      }
    case .longPress, .swipe:
      throw CrampetError(
        code: .unsupported,
        message: "Flows can't `\(action.kind.tool)` yet, so this recording can't become a flow")
    case .scroll(let direction):
      guard action.outcome == .changed else { return }
      let direction = Step.ScrollUntilVisible.Direction(direction)
      let count = scroll.map { $0.direction == direction ? $0.count + 1 : 1 } ?? 1
      scroll = (direction, count, scroll?.intent)
    case .hideKeyboard:
      guard action.outcome == .changed else { return }
      append(Drafted(.hideKeyboard, description: "Hide the keyboard"))
    case .handleAlert(let response):
      let (response, description): (Step.AlertResponse, String) =
        switch response {
        case .accept: (.accept, "Accept the alert")
        case .dismiss: (.dismiss, "Dismiss the alert")
        case .tap(let button): (.tap(button), "Tap \(button.quoted) on the alert")
        }
      append(Drafted(.handleAlert(response), description: description))
    case .waitFor(let state, let text, let waited):
      guard let selector = try selector(waitingFor: action.target, state, text: text) else {
        heldTimeout = timeout(after: waited)
        return
      }
      let wait =
        switch state {
        case .visible: Step.WaitFor(selector)
        case .gone: Step.WaitFor(selector, state: .absent)
        }
      let shown = action.target.map(\.fingerprint.name) ?? text?.quoted ?? ""
      var step = Drafted(
        .waitFor(wait),
        description: state == .visible ? "Wait for \(shown)" : "Wait for \(shown) to go")
      step.timeout = timeout(after: waited)
      step.note = selector.gradeNote
      if state == .visible { step.waitsFor = selector }
      try flushScroll(to: Step.Target(selector), name: shown)
      append(step)
    case .relaunch(let clearState):
      // What was scrolled is gone with the app.
      scroll = nil
      let launch = try AppLaunch(
        clearState: clearState, arguments: launch?.arguments ?? [],
        environment: launch?.environment ?? [:])
      let description = clearState ? "Relaunch the app with no data" : "Relaunch the app"
      append(Drafted(.launchApp(launch), description: description))
    }
  }

  mutating func add(_ assertion: InteractionTrace.ProposedAssertion) throws {
    let selector = try selectors(of: assertion.target)[0]
    var note = selector.gradeNote
    let action: Step.Action
    switch assertion.check {
    case .text(let text) where text.holdsSecret:
      action = .assertVisible(selector)
      note = "The text holds a secret, which flows can't assert: this checks the element shows"
    case .text(let text):
      let expected = try Template(text, variables: variables)
      action = .assertText(try Step.AssertText(selector, .equals(expected)))
    case .visible:
      action = .assertVisible(selector)
    }
    try flushScroll(to: Step.Target(selector), name: assertion.target.fingerprint.name)
    var step = Drafted(action, intent: assertion.intent)
    step.note = note
    append(step)
  }

  /// What a `wait_for` waits for: `nil` when no step can say it, and the wait's time goes to the
  /// next step. The `handleAlert` after a wait on a system surface waits for it anyway, and text
  /// with no element can't be told from a label, or from several matches, except by its absence.
  private func selector(
    waitingFor target: InteractionTrace.Target?, _ state: InteractionTrace.Action.WaitState,
    text: String?
  ) throws -> ElementSelector? {
    if let target {
      return target.fingerprint.isSystem ? nil : try selectors(of: target)[0]
    }
    guard state == .gone, let text = text?.selectable else { return nil }
    return try ElementSelector(text: .literal(text)).naming(variables)
  }

  private func selectors(of target: InteractionTrace.Target, allowingPoint: Bool = false) throws
    -> [ElementSelector]
  {
    try target.selectors(allowingPoint: allowingPoint).map { try $0.naming(variables) }
  }

  /// A step on the element `target` names, after the scrolls that brought it into view and in
  /// place of a wait for it.
  private mutating func add(
    on target: InteractionTrace.Target?, allowingPoint: Bool = false, _ description: String,
    _ action: (Step.Target) throws -> Step.Action
  ) throws {
    // `Action.init` checks this, but a decoded trace doesn't go through it.
    guard let target else {
      throw CrampetError.invalid("A traced action has lost the element it acted on")
    }
    let selectors = try selectors(of: target, allowingPoint: allowingPoint)
    let primary = selectors[0]
    // A fallback is only worth it for an identifier: a positional one would hide drift.
    let fallback = primary.grade == .a ? selectors.first { $0.grade == .b } : nil
    let stepTarget = Step.Target(primary, fallbacks: fallback.map { [$0] } ?? [])
    try flushScroll(to: stepTarget, name: target.fingerprint.name)
    var step = Drafted(try action(stepTarget), description: description)
    step.note = primary.gradeNote
    if steps.count > group, let last = steps.last, last.waitsFor == primary {
      step.timeout = last.timeout
      steps.removeLast()
    }
    append(step)
  }

  private mutating func flushScroll(to target: Step.Target, name: String) throws {
    guard let scroll else { return }
    self.scroll = nil
    guard target.selector.point == nil else {
      throw CrampetError.invalid(
        "Flows can't scroll to \(name): only a point on the screen finds it",
        hint: "Give it an accessibility identifier")
    }
    let maxScrolls = max(Step.ScrollUntilVisible.defaultMaxScrolls, scroll.count * 2)
    // Not `append`: a held timeout is for the step this scroll comes before.
    steps.append(
      Drafted(
        .scrollUntilVisible(
          try Step.ScrollUntilVisible(target, direction: scroll.direction, maxScrolls: maxScrolls)),
        intent: scroll.intent, description: "Scroll to \(name)"))
  }

  /// Twice what the trace waited, in whole seconds, when that's more than the default.
  private func timeout(after waited: Duration) -> Duration? {
    let needed = waited * 2
    guard needed > timeout else { return nil }
    return .seconds((needed.milliseconds + 999) / 1000)
  }
}

extension Step.ScrollUntilVisible.Direction {
  fileprivate init(_ direction: DeviceSession.ScrollDirection) {
    self =
      switch direction {
      case .up: .up
      case .down: .down
      case .left: .left
      case .right: .right
      }
  }
}

extension ElementSelector {
  /// This selector with each label and text that is exactly a plan variable's value written as
  /// that variable, as typed text is. Identifiers stay: they don't change between environments.
  fileprivate func naming(_ variables: [String: String]) throws -> ElementSelector {
    try ElementSelector(
      identifier: identifier, role: role, label: label?.naming(variables),
      text: text?.naming(variables), value: value, index: index,
      relations: relations.mapValues { try $0.naming(variables) }, point: point)
  }

  /// Says why a positional or coordinate selector was the best synthesis found.
  fileprivate var gradeNote: String? {
    switch grade {
    case .d: "Grade D selector: by position, nothing names this element alone"
    case .f: "Grade F selector: a point on the screen, nothing names this element"
    case .a, .b, .c: nil
    }
  }
}

extension ElementSelector.TextMatch {
  fileprivate func naming(_ variables: [String: String]) throws -> Self {
    guard case .equals(let template) = self, case .literal(let text)? = template.parts.first,
      template.parts.count == 1
    else { return self }
    return .equals(try Template(text, variables: variables))
  }
}

extension Template {
  /// `${vars.NAME}` for text that is exactly that variable's value, else this text as it is.
  /// - Parameter variables: variable names by value.
  fileprivate init(_ text: String, variables: [String: String]) throws {
    if let name = variables[text] {
      try self.init("${vars.\(name)}")
    } else {
      self.init(literal: text)
    }
  }
}

extension ElementFingerprint {
  /// How a step's description names it: what a user reads first.
  fileprivate var name: String {
    [label, text, identifier].compactMap(\.self).first { !$0.isBlank }?.quoted ?? "the \(role)"
  }
}

extension String {
  fileprivate var quoted: String { "“\(self)”" }

  fileprivate var lowercasedFirst: String { prefix(1).lowercased() + dropFirst() }
}
