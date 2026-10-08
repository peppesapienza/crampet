import CrampetPrimitives

// How a flow file spells a step and its action. The step's keys and its one action key share a
// mapping: `Step` checks the keys, `Step.Action` finds the action.

extension Step: Decodable {
  enum CodingKeys: String, CodingKey, CaseIterable {
    case id, intent, optional, timeoutMs, locked, note
  }

  public init(from decoder: any Decoder) throws {
    let fields = try decoder.strictContainer(
      keyedBy: CodingKeys.self, "a step", also: Action.Kind.stringValues,
      later: FlowFormat.laterStepKeys + FlowFormat.laterActions)
    let id = try fields.decode(ID.self, forKey: .id)
    let intent = try fields.decode(String.self, forKey: .intent)
    let action = try Action(from: decoder)
    let isOptional = try fields.decodeFlagIfPresent(forKey: .optional) ?? false
    let timeout = try fields.decodeIfPresent(Int.self, forKey: .timeoutMs).map {
      Duration.milliseconds($0)
    }
    let isLocked = try fields.decodeFlagIfPresent(forKey: .locked) ?? false
    let note = try fields.decodeIfPresent(String.self, forKey: .note)
    self = try decoder.checking {
      try Step(
        id: id, intent: intent, action: action, isOptional: isOptional, timeout: timeout,
        isLocked: isLocked, note: note)
    }
  }
}

extension Step.ID: Decodable {}

extension Step.Action: Decodable {
  /// The step's one action; `Step` reads the rest of the mapping.
  public init(from decoder: any Decoder) throws {
    let actions = try decoder.container(keyedBy: Kind.self)
    let kinds = Kind.allCases.filter(actions.contains)
    guard kinds.count == 1, let kind = kinds.first else {
      let names = kinds.map(\.rawValue).joined(separator: "`, `")
      throw ReadError(
        at: decoder.codingPath,
        kinds.isEmpty
          ? "The step has no action" : "The step has \(kinds.count) actions (`\(names)`)",
        hint: "Every step has exactly one action; split it into steps")
    }
    let arguments = try actions.superDecoder(forKey: kind)
    switch kind {
    case .launchApp:
      self = .launchApp(try AppLaunch(from: arguments))
    case .tapOn:
      try arguments.refuseKeys(
        except: Step.Target.CodingKeys.stringValues, in: kind.rawValue,
        later: FlowFormat.overrides)
      self = .tapOn(try Step.Target(from: arguments))
    case .inputText:
      self = .inputText(try Step.InputText(from: arguments))
    case .hideKeyboard:
      try arguments.refuseKeys(except: [], in: kind.rawValue)
      self = .hideKeyboard
    case .scrollUntilVisible:
      self = .scrollUntilVisible(try Step.ScrollUntilVisible(from: arguments))
    case .waitFor:
      self = .waitFor(try Step.WaitFor(from: arguments))
    case .assertVisible, .assertNotVisible:
      let fields = try arguments.strictContainer(
        keyedBy: SelectorKey.self, kind.rawValue, later: FlowFormat.overrides)
      let selector = try fields.decode(ElementSelector.self, forKey: .selector)
      self = kind == .assertVisible ? .assertVisible(selector) : .assertNotVisible(selector)
    case .assertText:
      self = .assertText(try Step.AssertText(from: arguments))
    case .handleAlert:
      self = .handleAlert(try Step.AlertResponse(from: arguments))
    case .runFlow:
      self = .runFlow(try Step.RunFlow(from: arguments))
    }
  }

  /// The arguments of an action that takes only a selector.
  enum SelectorKey: String, CodingKey, CaseIterable {
    case selector
  }
}

extension Step.Target {
  enum CodingKeys: String, CodingKey, CaseIterable {
    case selector, fallbacks
  }

  /// Reads `selector` and `fallbacks` from an action's arguments; the action checks the other
  /// keys, since it shares the mapping.
  init(from decoder: any Decoder) throws {
    let fields = try decoder.container(keyedBy: CodingKeys.self)
    let fallbacks = try fields.decodeIfPresent([ElementSelector].self, forKey: .fallbacks)
    if fallbacks?.isEmpty == true {
      throw ReadError(at: fields.codingPath + [CodingKeys.fallbacks], "`fallbacks` is empty")
    }
    self.init(
      try fields.decode(ElementSelector.self, forKey: .selector), fallbacks: fallbacks ?? [])
  }
}

extension Step.InputText: Decodable {
  enum CodingKeys: String, CodingKey, CaseIterable {
    case text, mode
  }

  public init(from decoder: any Decoder) throws {
    let fields = try decoder.strictContainer(
      keyedBy: CodingKeys.self, "inputText", also: Step.Target.CodingKeys.stringValues,
      later: FlowFormat.overrides)
    let targetFields = try decoder.container(keyedBy: Step.Target.CodingKeys.self)
    let target: Step.Target? =
      if targetFields.contains(.selector) {
        try Step.Target(from: decoder)
      } else if targetFields.contains(.fallbacks) {
        throw ReadError(
          at: targetFields.codingPath + [Step.Target.CodingKeys.fallbacks],
          "`fallbacks` needs a `selector`")
      } else {
        nil
      }
    self.init(
      into: target, text: try fields.decode(Template.self, forKey: .text),
      mode: try fields.decodeKeywordIfPresent(Mode.self, forKey: .mode, "mode") ?? .default)
  }
}

extension Step.ScrollUntilVisible: Decodable {
  enum CodingKeys: String, CodingKey, CaseIterable {
    case direction, maxScrolls
  }

  public init(from decoder: any Decoder) throws {
    let fields = try decoder.strictContainer(
      keyedBy: CodingKeys.self, "scrollUntilVisible", also: Step.Target.CodingKeys.stringValues,
      later: FlowFormat.overrides)
    let target = try Step.Target(from: decoder)
    let direction =
      try fields.decodeKeywordIfPresent(Direction.self, forKey: .direction, "direction")
      ?? .default
    let maxScrolls = try fields.decodeIfPresent(Int.self, forKey: .maxScrolls)
    self = try decoder.checking {
      try Self(
        target, direction: direction, maxScrolls: maxScrolls ?? Self.defaultMaxScrolls)
    }
  }
}

extension Step.WaitFor: Decodable {
  enum CodingKeys: String, CodingKey, CaseIterable {
    case selector, state
  }

  public init(from decoder: any Decoder) throws {
    let fields = try decoder.strictContainer(
      keyedBy: CodingKeys.self, "waitFor", later: FlowFormat.overrides)
    self.init(
      try fields.decode(ElementSelector.self, forKey: .selector),
      state: try fields.decodeKeywordIfPresent(State.self, forKey: .state, "state") ?? .default)
  }
}

extension Step.AssertText: Decodable {
  enum CodingKeys: String, CodingKey, CaseIterable {
    case selector
  }

  /// A selector and one of `equals`, `contains` and `matches`.
  public init(from decoder: any Decoder) throws {
    let fields = try decoder.strictContainer(
      keyedBy: CodingKeys.self, "assertText",
      also: ElementSelector.TextMatch.CodingKeys.stringValues, later: FlowFormat.overrides)
    let expected = try ElementSelector.TextMatch(
      oneOf: ElementSelector.TextMatch.CodingKeys.allCases, in: decoder, "assertText")
    let selector = try fields.decode(ElementSelector.self, forKey: .selector)
    self = try decoder.checking { try Self(selector, expected) }
  }
}

extension Step.AlertResponse: Decodable {
  enum CodingKeys: String, CodingKey, CaseIterable {
    case action, button
  }

  public init(from decoder: any Decoder) throws {
    let fields = try decoder.strictContainer(keyedBy: CodingKeys.self, "handleAlert")
    let action = try fields.decodeKeyword(
      FlowFormat.AlertAction.self, forKey: .action, "alert action")
    switch (action, try fields.decodeIfPresent(String.self, forKey: .button)) {
    case (.accept, nil): self = .accept
    case (.dismiss, nil): self = .dismiss
    case (.tap, let button?): self = .tap(button)
    case (.tap, nil):
      throw ReadError(at: decoder.codingPath, "`action: tap` needs the `button` to tap")
    case (_, _?):
      throw ReadError(
        at: fields.codingPath + [CodingKeys.button], "`button` only goes with `action: tap`")
    }
  }
}

extension Step.RunFlow: Decodable {
  enum CodingKeys: String, CodingKey, CaseIterable {
    case ref, vars
  }

  public init(from decoder: any Decoder) throws {
    let fields = try decoder.strictContainer(keyedBy: CodingKeys.self, "runFlow")
    let ref = try fields.decode(FlowID.self, forKey: .ref)
    let vars = try fields.decodeIfPresent([String: Template].self, forKey: .vars) ?? [:]
    self = try decoder.checking { try Self(ref, vars: vars) }
  }
}
