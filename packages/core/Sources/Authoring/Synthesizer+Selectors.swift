import CrampetDevice
import CrampetExecution
import CrampetFlows
import CrampetPrimitives
import Foundation

extension InteractionTrace.Target {
  /// The selectors that find this element alone on its screen, best first (docs/03-domain-model.md,
  /// Authoring). "Alone" is what a run would see (`SelectorMatcher`, D16, D21), and the match must
  /// have this fingerprint (D33).
  ///
  /// - Parameter allowingPoint: a `point` comes last; only `tapOn` can run one.
  /// - Throws: `INVALID_ARGS` for an element on a system surface, which flows answer with
  ///   `handleAlert`, or when nothing finds it alone and a point isn't allowed.
  func selectors(allowingPoint: Bool) throws -> [ElementSelector] {
    guard !fingerprint.isSystem else {
      throw CrampetError.invalid(
        "A traced action targets \(fingerprint.role) on a system surface, which flows can't select",
        hint: "System prompts are `handleAlert` steps or the runner's interruptions (D15)")
    }
    let anchors = try fingerprint.ancestry.compactMap { try $0.selector }
    let identified = try fingerprint.identifier?.selectable.map {
      try ElementSelector(identifier: .literal($0))
    }
    // The label first: what a user reads, and iOS's accessible name (D64).
    var named: [ElementSelector] = []
    if let label = fingerprint.label?.selectable {
      named.append(try ElementSelector(role: fingerprint.role, label: .literal(label)))
    }
    if let text = fingerprint.text?.selectable, text != fingerprint.label {
      named.append(try ElementSelector(role: fingerprint.role, text: .literal(text)))
    }
    let names = [identified].compactMap(\.self) + named
    var found: [ElementSelector] = []
    for name in names {
      for candidate in try [name] + anchors.map({ try name.inside($0) })
      where try finds(candidate) {
        found.append(candidate)
      }
    }
    let byRole = try ElementSelector(role: fingerprint.role)
    if try finds(byRole) { found.append(byRole) }
    for base in named + [byRole] {
      if let indexed = try indexed(base), try finds(indexed) { found.append(indexed) }
    }
    if allowingPoint { found.append(try point) }
    guard !found.isEmpty else {
      throw CrampetError.invalid(
        "No selector finds the traced \(fingerprint.role) alone on its screen",
        hint: "Give it an accessibility identifier")
    }
    return found
  }

  private static let matcher = SelectorMatcher { variable in
    // Synthesis writes literals only.
    throw CrampetError(code: .internal, message: "A synthesised selector has \(variable)")
  }

  private func finds(_ selector: ElementSelector) throws -> Bool {
    guard case .one(let node) = try Self.matcher.match(selector, in: screen) else { return false }
    return screen.fingerprint(of: node.ref) == fingerprint
  }

  /// `base` with the index of this element among its matches, in tree order.
  private func indexed(_ base: ElementSelector) throws -> ElementSelector? {
    guard case .ambiguous(let nodes) = try Self.matcher.match(base, in: screen),
      let index = nodes.firstIndex(where: { screen.fingerprint(of: $0.ref) == fingerprint })
    else { return nil }
    return try base.with(index: index)
  }

  /// The middle of its frame, normalised to the screen and rounded to a thousandth.
  private var point: ElementSelector {
    get throws {
      let frame = fingerprint.frame
      func normalised(_ value: Double, _ length: Double) -> Double {
        guard length > 0 else { return 0.5 }
        return (min(max(value / length, 0), 1) * 1000).rounded() / 1000
      }
      return try ElementSelector(
        point: Point(
          x: normalised(frame.x + frame.width / 2, screen.screen.width),
          y: normalised(frame.y + frame.height / 2, screen.screen.height)))
    }
  }
}

extension ElementFingerprint.Ancestor {
  /// The ancestor by its identifier, else its role and label or text; `nil` when it has none.
  fileprivate var selector: ElementSelector? {
    get throws {
      if let identifier = identifier?.selectable {
        try ElementSelector(identifier: .literal(identifier))
      } else if let label = label?.selectable {
        try ElementSelector(role: role, label: .literal(label))
      } else if let text = text?.selectable {
        try ElementSelector(role: role, text: .literal(text))
      } else {
        nil
      }
    }
  }
}

extension ElementSelector {
  fileprivate func inside(_ anchor: ElementSelector) throws -> ElementSelector {
    try with(relations: relations.merging([.childOf: anchor]) { $1 })
  }

  fileprivate func with(index: Int? = nil, relations: [Relation: ElementSelector]? = nil) throws
    -> ElementSelector
  {
    try ElementSelector(
      identifier: identifier, role: role, label: label, text: text, value: value,
      index: index ?? self.index, relations: relations ?? self.relations)
  }
}

extension ElementSelector.TextMatch {
  /// Exactly this text, from the app: a `$` in it is the app's, not a variable.
  static func literal(_ string: String) -> Self { .equals(Template(literal: string)) }
}

extension String {
  /// Whether redaction put a `${secrets.NAME}` here: the run sees the value, so it can't match.
  var holdsSecret: Bool { (try? Template(self))?.containsSecret == true }

  /// This string, if a selector can use it.
  var selectable: String? { isBlank || holdsSecret ? nil : self }
}
