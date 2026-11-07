extension Step {
  /// This step with `action` swapped, every other field kept.
  ///
  /// Comparing the result to another step tells whether anything but the action differs, so a
  /// field added to `Step` later is covered without anyone extending a list (boundary 6).
  public func replacingAction(_ action: Action) throws -> Step {
    try Step(
      id: id, intent: intent, action: action, isOptional: isOptional, timeout: timeout,
      isLocked: isLocked, note: note)
  }
}

extension Flow {
  /// This flow with `steps` swapped, every other field kept (see `Step.replacingAction`).
  public func replacingSteps(_ steps: [Step]) throws -> Flow {
    try Flow(
      id: id, name: name, intent: intent, tags: tags, environments: environments,
      preconditions: preconditions, steps: steps)
  }
}
