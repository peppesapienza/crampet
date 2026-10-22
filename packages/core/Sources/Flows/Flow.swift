import CrampetPrimitives

/// A deterministic test of one user journey: the aggregate of the Flows context, read from and
/// written to `.crampet/flows/**/<name>.flow.yaml` (docs/04-flow-format.md).
///
/// Invariants, checked by `init`: at least one step, unique step ids, tags and environments, and a
/// well-formed id.
public struct Flow: Hashable, Sendable {
  /// The format version this Crampet reads and writes. `0` is unstable (D17).
  public static let formatVersion = 0
  /// How a flow file's name ends: `.crampet/flows/**/<name>.flow.yaml`.
  public static let fileExtension = ".flow.yaml"

  public let id: FlowID
  public let name: String
  /// The user journey it tests: the original prompt, refined.
  public let intent: String
  /// For selecting flows (`crampet run --tag smoke`).
  public let tags: [String]
  /// The environments it runs in, as `crampet.yaml` declares them (D41); empty means any.
  public let environments: [String]
  public let preconditions: Preconditions
  public let steps: [Step]

  public init(
    id: FlowID, name: String, intent: String, tags: [String] = [], environments: [String] = [],
    preconditions: Preconditions = Preconditions(), steps: [Step]
  ) throws {
    self.id = id
    self.name = name
    self.intent = intent
    self.tags = tags
    self.environments = environments
    self.preconditions = preconditions
    self.steps = steps

    guard id.isWellFormed else {
      throw CrampetError.flowInvalid(
        "`\(id)` isn't a valid flow id",
        hint: "Use dot-separated names of letters, digits, `-` and `_`, e.g. auth.login")
    }
    guard !name.allSatisfy(\.isWhitespace) else {
      throw CrampetError.flowInvalid("A flow needs a `name`")
    }
    guard !intent.allSatisfy(\.isWhitespace) else {
      throw CrampetError.flowInvalid("A flow needs an `intent`")
    }
    guard !steps.isEmpty else {
      throw CrampetError.flowInvalid("A flow needs at least one step")
    }
    if let duplicate = steps.map(\.id.rawValue).firstDuplicate {
      throw CrampetError.flowInvalid("Two steps have the id `\(duplicate)`")
    }
    for (list, key) in [(tags, "tags"), (environments, "env")] {
      if let duplicate = list.firstDuplicate {
        throw CrampetError.flowInvalid("`\(duplicate)` is in `\(key)` twice")
      }
      if list.contains(where: { $0.allSatisfy(\.isWhitespace) }) {
        throw CrampetError.flowInvalid("`\(key)` has an empty entry")
      }
    }
  }

  public subscript(step id: Step.ID) -> Step? { steps.first { $0.id == id } }

  /// The weakest grade among its steps' selectors (selector debt, docs/04-flow-format.md); `nil`
  /// when no step finds an element.
  public var weakestSelectorGrade: ElementSelector.Grade? { steps.compactMap(\.grade).max() }

  /// Its `runFlow` steps' calls, in step order.
  public var calls: [Step.RunFlow] {
    steps.compactMap { if case .runFlow(let call) = $0.action { call } else { nil } }
  }
}

extension Flow {
  /// What must hold before the first step.
  public struct Preconditions: Hashable, Sendable {
    /// Launch the app this way before the first step; `nil` leaves launching to the steps.
    public let launchApp: AppLaunch?
    /// Set before launch, so their prompts don't appear (D15).
    public let permissions: [Permission: Permission.State]
    /// Whether the OS's own prompts that Crampet can prevent are prevented (D28). `nil` says
    /// nothing: a top-level flow prevents them, a called flow keeps its caller's choice.
    public let systemPrompts: SystemPrompts?

    public init(
      launchApp: AppLaunch? = nil, permissions: [Permission: Permission.State] = [:],
      systemPrompts: SystemPrompts? = nil
    ) {
      self.launchApp = launchApp
      self.permissions = permissions
      self.systemPrompts = systemPrompts
    }

    public var isEmpty: Bool { launchApp == nil && permissions.isEmpty && systemPrompts == nil }

    /// The OS's own prompts that no journey asks for, which Crampet can stop from showing: iOS's
    /// "Save Password?" after a sign-in, for now (D28). Permission prompts are `permissions`.
    public enum SystemPrompts: String, Hashable, Sendable, CaseIterable {
      /// Switch them off, so they never interrupt a step.
      case prevent
      /// Let them show; the flow answers them with `handleAlert` steps.
      case show
    }
  }
}

extension CrampetError {
  static func flowInvalid(_ message: String, hint: String? = nil) -> CrampetError {
    CrampetError(code: .flowInvalid, message: message, hint: hint)
  }
}

extension Array where Element: Hashable {
  /// The first element that appears a second time.
  var firstDuplicate: Element? {
    var seen = Set<Element>()
    return first { !seen.insert($0).inserted }
  }
}
