/// Shows each of a set of secrets' values as `${secrets.NAME}` wherever it appears in a string, so
/// text that may have been typed or echoed can leave the process (boundary 7). The one
/// implementation: `Snapshot` and every `LoggedEvent` use it.
///
/// Build it once, apply it to many strings. Matching is a single left-to-right pass where the
/// longest value wins, so a secret containing another is replaced whole and a replacement is never
/// rescanned.
public struct SecretRedaction: Sendable {
  /// Values longest first, with the text that stands for each.
  private let replacements: [(value: String, shown: String)]

  /// Redacting nothing: `redacting(_:)` returns its argument.
  public static let none = SecretRedaction([:])

  /// Empty values are skipped: they would match everywhere.
  public init(_ secrets: [String: String]) {
    replacements = secrets.filter { !$0.value.isEmpty }
      // Equal lengths sort by name, so the result doesn't depend on dictionary order.
      .sorted { ($0.value.count, $1.key) > ($1.value.count, $0.key) }
      .map { (value: $0.value, shown: "${secrets.\($0.key)}") }
  }

  /// Whether there is nothing to redact, so callers can skip rebuilding what they would map.
  public var isEmpty: Bool { replacements.isEmpty }

  /// `string` with each secret's value replaced by `${secrets.NAME}`.
  public func redacting(_ string: String) -> String {
    guard !replacements.isEmpty else { return string }
    var redacted = ""
    var rest = string[...]
    while let first = rest.first {
      if let match = replacements.first(where: { rest.hasPrefix($0.value) }) {
        redacted += match.shown
        rest = rest.dropFirst(match.value.count)
      } else {
        redacted.append(first)
        rest = rest.dropFirst()
      }
    }
    return redacted
  }
}

extension SecretRedaction: CustomStringConvertible, CustomDebugStringConvertible, CustomReflectable
{
  /// Shows the placeholders, never the values.
  public var description: String {
    "SecretRedaction(\(replacements.map(\.shown).sorted().joined(separator: ", ")))"
  }
  public var debugDescription: String { description }
  public var customMirror: Mirror {
    Mirror(self, children: ["placeholders": replacements.map(\.shown).sorted()])
  }
}

extension String {
  /// With the value of each of `secrets` (by name) shown as `${secrets.NAME}`; see `SecretRedaction`.
  public func redactingSecrets(_ secrets: [String: String]) -> String {
    SecretRedaction(secrets).redacting(self)
  }
}

extension CrampetError {
  /// With secrets' values shown as `${secrets.NAME}` in its message and hint, which can quote
  /// what was typed or shown.
  public func redacting(_ redaction: SecretRedaction) -> CrampetError {
    CrampetError(
      code: code, message: redaction.redacting(message), hint: hint.map(redaction.redacting))
  }
}
