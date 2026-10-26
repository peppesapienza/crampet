// Every `Template` a flow resolves, so a run can check the variables it needs before it starts
// (docs/04-flow-format.md, Variables) rather than at the step that uses one.

extension Flow.Preconditions {
  public var templates: [Template] { launchApp?.templates ?? [] }
}

extension Step.Action {
  /// The templates the step resolves, in its own flow's variables: for `runFlow`, the values it
  /// passes, not the called flow's templates.
  public var templates: [Template] {
    switch self {
    case .launchApp(let launch): launch.templates
    case .tapOn(let target): target.templates
    case .inputText(let input): (input.target?.templates ?? []) + [input.text]
    case .hideKeyboard, .handleAlert: []
    case .scrollUntilVisible(let scroll): scroll.target.templates
    case .waitFor(let wait): wait.selector.templates
    case .assertVisible(let selector), .assertNotVisible(let selector): selector.templates
    case .assertText(let assertion):
      assertion.selector.templates + (assertion.expected.template.map { [$0] } ?? [])
    case .runFlow(let call): call.vars.sorted { $0.key < $1.key }.map(\.value)
    }
  }
}

extension AppLaunch {
  var templates: [Template] { arguments + environment.sorted { $0.key < $1.key }.map(\.value) }
}

extension Step.Target {
  var templates: [Template] { ([selector] + fallbacks).flatMap(\.templates) }
}

extension ElementSelector {
  /// The templates of its text keys and of the selectors it's relative to.
  var templates: [Template] {
    [identifier, label, text, value].compactMap { $0?.template }
      + relations.sorted { $0.key.rawValue < $1.key.rawValue }.flatMap(\.value.templates)
  }
}

extension ElementSelector.TextMatch {
  /// `nil` for a pattern, which has no variables.
  var template: Template? {
    switch self {
    case .equals(let template), .contains(let template): template
    case .matches: nil
    }
  }
}

extension Flow {
  /// The `${vars.…}` names its own preconditions and steps use, sorted, each once; not those of
  /// the flows it calls, which get them through `runFlow`'s values or their own environment.
  public var valueNames: [String] {
    variableNames { if case .value(let name) = $0 { name } else { nil } }
  }

  /// The `${secrets.…}` names its own preconditions and steps use, as `valueNames`.
  public var secretNames: [String] {
    variableNames { if case .secret(let name) = $0 { name } else { nil } }
  }

  private func variableNames(_ name: (Template.Variable) -> String?) -> [String] {
    let templates = preconditions.templates + steps.flatMap(\.action.templates)
    let names = templates.flatMap(\.parts).compactMap { part in
      if case .variable(let variable) = part { name(variable) } else { nil }
    }
    return Set(names).sorted()
  }
}
