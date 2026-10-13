import CrampetPrimitives

/// One step of a flow: what it's for (`intent`) and exactly one action. Patches address steps by
/// `id`, never by position (docs/04-flow-format.md, Step fields).
public struct Step: Hashable, Sendable {
  /// Unique within its flow and stable across edits, e.g. `s4`: letters, digits, `-` and `_`.
  public struct ID: RawRepresentable, Hashable, Codable, Sendable, ExpressibleByStringLiteral,
    CustomStringConvertible
  {
    public let rawValue: String
    public init(rawValue: String) { self.rawValue = rawValue }
    public init(stringLiteral value: String) { self.init(rawValue: value) }
    public var description: String { rawValue }

    var isWellFormed: Bool { rawValue.isIDSegment }
  }

  public let id: ID
  /// What the step is for, so a heal can change *how* it's done without changing *what* it does.
  public let intent: String
  public let action: Action
  /// When the step's element doesn't show within the timeout, skip the step instead of failing.
  public let isOptional: Bool
  /// How long the step waits for its element (D14); `nil` is the project's default.
  public let timeout: Duration?
  /// Heals may not remove or loosen it (boundary 6).
  public let isLocked: Bool
  /// A note for humans; YAML comments aren't kept, so notes go here.
  public let note: String?

  /// - Throws: `FLOW_INVALID` for a malformed id, an empty intent, a timeout that isn't positive,
  ///   an optional step that's locked or an assertion, or a timeout on an action that doesn't wait.
  public init(
    id: ID, intent: String, action: Action, isOptional: Bool = false, timeout: Duration? = nil,
    isLocked: Bool = false, note: String? = nil
  ) throws {
    self.id = id
    self.intent = intent
    self.action = action
    self.isOptional = isOptional
    self.timeout = timeout
    self.isLocked = isLocked
    self.note = note

    guard id.isWellFormed else {
      throw CrampetError.flowInvalid(
        "`\(id)` isn't a valid step id", hint: "Use letters, digits, `-` and `_`, e.g. s4")
    }
    guard !intent.allSatisfy(\.isWhitespace) else {
      throw CrampetError.flowInvalid("Every step needs an `intent`")
    }
    if let timeout {
      guard timeout > .zero else {
        throw CrampetError.flowInvalid("`timeoutMs` must be more than 0")
      }
      guard action.waits else {
        throw CrampetError.flowInvalid(
          "`\(action.kind.rawValue)` doesn't wait, so it can't have `timeoutMs`")
      }
    }
    if isOptional {
      guard !isLocked else {
        throw CrampetError.flowInvalid("A locked step can't be optional")
      }
      guard !action.isAssertion else {
        throw CrampetError.flowInvalid(
          "An assertion can't be optional: it would never fail",
          hint: "Use waitFor for something that may or may not show")
      }
    }
  }

  /// The selector's grade, for steps that find an element; `nil` for the others.
  public var grade: ElementSelector.Grade? { action.selector?.grade }
}
