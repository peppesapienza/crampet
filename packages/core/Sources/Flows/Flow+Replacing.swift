// Copies with some fields swapped, and the first field two values differ in. Comparing a copy to
// another value tells whether anything else differs, so a field added later is covered without
// anyone extending a list (boundary 6). Keep the field-by-field rebuilds here, one per type.

extension Step {
  /// This step with `intent`, `action`, `isOptional` and `note` swapped, the rest kept.
  public func replacing(
    intent: String, action: Action, isOptional: Bool, note: String?
  ) throws -> Step {
    try Step(
      id: id, intent: intent, action: action, isOptional: isOptional, timeout: timeout,
      isLocked: isLocked, note: note)
  }

  /// This step with `action` swapped, every other field kept.
  public func replacingAction(_ action: Action) throws -> Step {
    try replacing(intent: intent, action: action, isOptional: isOptional, note: note)
  }

  /// The key in a flow file of the first field besides `id` that differs in `other` and isn't in
  /// `ignoring`, for error messages; the action's kind when no other does.
  public func firstDifference(from other: Step, ignoring: Set<String> = []) -> String {
    let fields: [(String, Bool)] = [
      ("intent", intent == other.intent),
      ("optional", isOptional == other.isOptional),
      ("timeoutMs", timeout == other.timeout),
      ("locked", isLocked == other.isLocked),
      ("note", note == other.note),
    ]
    return fields.first { !$0.1 && !ignoring.contains($0.0) }?.0 ?? action.kind.rawValue
  }
}

extension Step.Action {
  /// This action acting on `target` instead, when it acts on one; otherwise itself. Comparing the
  /// result tells whether anything but the target differs.
  public func replacingTarget(_ target: Step.Target?) -> Self {
    guard let target, self.target != nil else { return self }
    switch self {
    case .tapOn:
      return .tapOn(target)
    case .inputText(let input):
      return .inputText(Step.InputText(into: target, text: input.text, mode: input.mode))
    case .scrollUntilVisible(let scroll):
      // Can't throw: `maxScrolls` is the valid one it has.
      let replaced = try? Step.ScrollUntilVisible(
        target, direction: scroll.direction, maxScrolls: scroll.maxScrolls)
      return replaced.map(Self.scrollUntilVisible) ?? self
    case .launchApp, .hideKeyboard, .waitFor, .assertVisible, .assertNotVisible, .assertText,
      .handleAlert, .runFlow:
      return self
    }
  }
}

extension Flow {
  /// This flow with `name`, `intent` and `steps` swapped, the rest kept.
  public func replacing(name: String, intent: String, steps: [Step]) throws -> Flow {
    try Flow(
      id: id, name: name, intent: intent, tags: tags, environments: environments,
      preconditions: preconditions, steps: steps)
  }

  /// This flow with `steps` swapped, every other field kept.
  public func replacingSteps(_ steps: [Step]) throws -> Flow {
    try replacing(name: name, intent: intent, steps: steps)
  }

  /// The key in a flow file of the first of its own fields that differs in `other` and isn't in
  /// `ignoring`, for error messages; `steps` when no other does.
  public func firstDifference(from other: Flow, ignoring: Set<String> = []) -> String {
    let fields: [(String, Bool)] = [
      ("id", id == other.id),
      ("name", name == other.name),
      ("intent", intent == other.intent),
      ("tags", tags == other.tags),
      ("env", environments == other.environments),
      ("preconditions", preconditions == other.preconditions),
    ]
    return fields.first { !$0.1 && !ignoring.contains($0.0) }?.0 ?? "steps"
  }
}
