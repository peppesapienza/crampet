import CrampetPrimitives
import CrampetYAML

extension Flow {
  /// The flow in canonical form: fixed key order and layout, defaults left out, so the same flow
  /// always gives the same text and a patch gives a minimal diff. `Flow(yaml: flow.yaml)` is
  /// `flow`.
  ///
  /// Layout: block mappings down to each action's arguments; selectors, lists and small mappings
  /// in flow style on one line. Values from the app or the user (selector strings, typed text,
  /// launch arguments) are always double-quoted; names (ids, intents, tags) only when plain YAML
  /// would misread them. Comments aren't kept (O4); notes go in `note`.
  public var yaml: String {
    var writer = FlowWriter()
    writer.write(self)
    return writer.text
  }
}

extension ElementSelector: CustomStringConvertible {
  /// As a flow file writes it: `{ role: button, label: "Continue" }`.
  public var description: String { FlowWriter().selector(self) }
}

extension ElementSelector.TextMatch: CustomStringConvertible {
  /// As a flow file writes it: `"Continue"`, `{ contains: "card" }`.
  public var description: String { FlowWriter().textMatch(self) }
}

private struct FlowWriter: YAMLWriting {
  private typealias FlowKey = Flow.CodingKeys
  private typealias StepKey = Step.CodingKeys
  private typealias LaunchKey = AppLaunch.CodingKeys
  private typealias SelectorKey = ElementSelector.CodingKeys

  var lines: [String] = []

  mutating func write(_ flow: Flow) {
    line(0, FlowKey.crampet, "\(Flow.formatVersion)")
    line(0, FlowKey.id, plain(flow.id.rawValue))
    line(0, FlowKey.name, plain(flow.name))
    line(0, FlowKey.intent, plain(flow.intent))
    if !flow.tags.isEmpty { line(0, FlowKey.tags, list(flow.tags.map(flowPlain))) }
    if !flow.environments.isEmpty {
      line(0, FlowKey.env, list(flow.environments.map(flowPlain)))
    }
    if !flow.preconditions.isEmpty {
      line(0, FlowKey.preconditions)
      if let launch = flow.preconditions.launchApp { write(launch, at: 1) }
      if !flow.preconditions.permissions.isEmpty {
        let permissions = flow.preconditions.permissions.sorted {
          $0.key.rawValue < $1.key.rawValue
        }
        line(
          1, Flow.Preconditions.CodingKeys.permissions,
          map(
            permissions.map {
              (AnyKey($0.key.rawValue), FlowFormat.PermissionGrant($0.value).rawValue)
            }))
      }
      if let prompts = flow.preconditions.systemPrompts {
        line(1, Flow.Preconditions.CodingKeys.systemPrompts, prompts.rawValue)
      }
    }
    line(0, FlowKey.steps)
    for step in flow.steps { write(step) }
  }

  private mutating func write(_ step: Step) {
    lines.append("  - \(StepKey.id.stringValue): \(plain(step.id.rawValue))")
    line(2, StepKey.intent, plain(step.intent))
    write(step.action, at: 2)
    if step.isOptional { line(2, StepKey.optional, "true") }
    if let timeout = step.timeout { line(2, StepKey.timeoutMs, "\(timeout.milliseconds)") }
    if step.isLocked { line(2, StepKey.locked, "true") }
    if let note = step.note { line(2, StepKey.note, plain(note)) }
  }

  private mutating func write(_ action: Step.Action, at level: Int) {
    let kind = action.kind
    switch action {
    case .launchApp(let launch):
      write(launch, at: level)
    case .tapOn(let target):
      line(level, kind)
      write(target, at: level + 1)
    case .inputText(let input):
      typealias Key = Step.InputText.CodingKeys
      line(level, kind)
      if let target = input.target { write(target, at: level + 1) }
      line(level + 1, Key.text, quoted(input.text))
      if input.mode != .default { line(level + 1, Key.mode, input.mode.rawValue) }
    case .hideKeyboard:
      line(level, kind, "{}")
    case .scrollUntilVisible(let scroll):
      typealias Key = Step.ScrollUntilVisible.CodingKeys
      line(level, kind)
      write(scroll.target, at: level + 1)
      if scroll.direction != .default {
        line(level + 1, Key.direction, scroll.direction.rawValue)
      }
      if scroll.maxScrolls != Step.ScrollUntilVisible.defaultMaxScrolls {
        line(level + 1, Key.maxScrolls, "\(scroll.maxScrolls)")
      }
    case .waitFor(let wait):
      typealias Key = Step.WaitFor.CodingKeys
      line(level, kind)
      line(level + 1, Key.selector, selector(wait.selector))
      if wait.state != .default { line(level + 1, Key.state, wait.state.rawValue) }
    case .assertVisible(let element), .assertNotVisible(let element):
      line(level, kind)
      line(level + 1, Step.Action.SelectorKey.selector, selector(element))
    case .assertText(let assertion):
      line(level, kind)
      line(level + 1, Step.AssertText.CodingKeys.selector, selector(assertion.selector))
      line(level + 1, assertion.expected.key, quoted(assertion.expected.source))
    case .handleAlert(let response):
      typealias Key = Step.AlertResponse.CodingKeys
      line(level, kind)
      line(level + 1, Key.action, FlowFormat.AlertAction(response).rawValue)
      if case .tap(let button) = response { line(level + 1, Key.button, quoted(button)) }
    case .runFlow(let call):
      typealias Key = Step.RunFlow.CodingKeys
      line(level, kind)
      line(level + 1, Key.ref, plain(call.ref.rawValue))
      if !call.vars.isEmpty { line(level + 1, Key.vars, templates(call.vars)) }
    }
  }

  /// `launchApp`, as a precondition or a step.
  private mutating func write(_ launch: AppLaunch, at level: Int) {
    let key = Step.Action.Kind.launchApp
    guard launch.clearState || !launch.arguments.isEmpty || !launch.environment.isEmpty else {
      line(level, key, "{}")
      return
    }
    line(level, key)
    if launch.clearState { line(level + 1, LaunchKey.clearState, "true") }
    if !launch.arguments.isEmpty {
      line(level + 1, LaunchKey.arguments, list(launch.arguments.map(quoted)))
    }
    if !launch.environment.isEmpty {
      line(level + 1, LaunchKey.environment, templates(launch.environment))
    }
  }

  private mutating func write(_ target: Step.Target, at level: Int) {
    line(level, Step.Target.CodingKeys.selector, selector(target.selector))
    if !target.fallbacks.isEmpty {
      line(level, Step.Target.CodingKeys.fallbacks, list(target.fallbacks.map(selector)))
    }
  }

  // MARK: Flow-style values

  fileprivate func selector(_ selector: ElementSelector) -> String {
    if let point = selector.point {
      return map([
        (SelectorKey.point, map([(AnyKey("x"), "\(point.x)"), (AnyKey("y"), "\(point.y)")]))
      ])
    }
    var pairs: [(any CodingKey, String)] = []
    if let identifier = selector.identifier {
      pairs.append((SelectorKey.id, textMatch(identifier)))
    }
    if let role = selector.role { pairs.append((SelectorKey.role, role.rawValue)) }
    if let label = selector.label { pairs.append((SelectorKey.label, textMatch(label))) }
    if let text = selector.text { pairs.append((SelectorKey.text, textMatch(text))) }
    if let value = selector.value { pairs.append((SelectorKey.value, textMatch(value))) }
    if let index = selector.index { pairs.append((SelectorKey.index, "\(index)")) }
    for relation in ElementSelector.Relation.allCases {
      if let anchor = selector.relations[relation] {
        pairs.append((relation, self.selector(anchor)))
      }
    }
    return map(pairs)
  }

  fileprivate func textMatch(_ match: ElementSelector.TextMatch) -> String {
    if case .equals = match { return quoted(match.source) }
    return map([(match.key, quoted(match.source))])
  }

  private func templates(_ values: [String: Template]) -> String {
    map(values.sorted { $0.key < $1.key }.map { (AnyKey(flowPlain($0.key)), quoted($0.value)) })
  }

  private func quoted(_ template: Template) -> String { quoted(template.description) }
}
