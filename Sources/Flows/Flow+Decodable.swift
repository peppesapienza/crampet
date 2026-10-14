import CrampetPrimitives
import CrampetYAML

// How a flow file spells a flow, its preconditions and an app launch. Read with `Flow(yaml:)`,
// which locates errors; the `CodingKeys` are also the keys the canonical writer writes.

extension Flow: Decodable {
  enum CodingKeys: String, CodingKey, CaseIterable {
    case crampet, id, name, intent, tags, env, preconditions, steps
  }

  public init(from decoder: any Decoder) throws {
    let fields = try decoder.strictContainer(
      keyedBy: CodingKeys.self, "the flow", later: FlowFormat.laterFlowKeys)
    let version = try fields.decode(Int.self, forKey: .crampet)
    guard version == Self.formatVersion else {
      throw ReadError(
        at: fields.codingPath + [CodingKeys.crampet],
        "This Crampet reads flow format \(Self.formatVersion), not \(version)",
        hint: "Format 0 is unstable; edit the file to match docs/04-flow-format.md")
    }
    let id = try fields.decode(FlowID.self, forKey: .id)
    let name = try fields.decode(String.self, forKey: .name)
    let intent = try fields.decode(String.self, forKey: .intent)
    let tags = try fields.decodeIfPresent([String].self, forKey: .tags) ?? []
    let environments = try fields.decodeIfPresent([String].self, forKey: .env) ?? []
    let preconditions =
      try fields.decodeIfPresent(Preconditions.self, forKey: .preconditions) ?? Preconditions()
    let steps = try fields.decode([Step].self, forKey: .steps)
    self = try decoder.checking {
      try Flow(
        id: id, name: name, intent: intent, tags: tags, environments: environments,
        preconditions: preconditions, steps: steps)
    }
  }
}

extension Flow.Preconditions: Decodable {
  enum CodingKeys: String, CodingKey, CaseIterable {
    case launchApp, permissions, systemPrompts
  }

  public init(from decoder: any Decoder) throws {
    let fields = try decoder.strictContainer(
      keyedBy: CodingKeys.self, "preconditions", later: FlowFormat.laterPreconditionKeys)
    var permissions: [Permission: Permission.State] = [:]
    if fields.contains(.permissions) {
      let settings = try fields.nestedContainer(keyedBy: AnyKey.self, forKey: .permissions)
      for key in settings.allKeys {
        let permission = try Permission(
          keyword: key.stringValue, "a permission", at: settings.codingPath + [key], isKey: true)
        permissions[permission] =
          try settings.decodeKeyword(
            FlowFormat.PermissionGrant.self, forKey: key, "a permission setting"
          ).state
      }
    }
    self.init(
      launchApp: try fields.decodeIfPresent(AppLaunch.self, forKey: .launchApp),
      permissions: permissions,
      systemPrompts: try fields.decodeKeywordIfPresent(
        SystemPrompts.self, forKey: .systemPrompts, "a systemPrompts setting"))
  }
}

extension AppLaunch: Decodable {
  enum CodingKeys: String, CodingKey, CaseIterable {
    case clearState, arguments, environment
  }

  public init(from decoder: any Decoder) throws {
    let fields = try decoder.strictContainer(keyedBy: CodingKeys.self, "launchApp")
    let clearState = try fields.decodeFlagIfPresent(forKey: .clearState) ?? false
    let arguments = try fields.decodeIfPresent([Template].self, forKey: .arguments) ?? []
    let environment =
      try fields.decodeIfPresent([String: Template].self, forKey: .environment) ?? [:]
    self = try decoder.checking {
      try AppLaunch(clearState: clearState, arguments: arguments, environment: environment)
    }
  }
}

extension Template: Decodable {
  /// A string, checked for variables when it's read.
  public init(from decoder: any Decoder) throws {
    let string = try decoder.singleValueContainer().decode(String.self)
    self = try decoder.checking { try Template(string) }
  }
}
