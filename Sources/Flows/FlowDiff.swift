/// What changed between two versions of a flow, line by line in their canonical text, for review: a
/// patch shows as this, never as JSON (docs/04-flow-format.md, Versioning & patches). The canonical
/// writer keeps layout fixed, so only changed content shows.
public struct FlowDiff: Hashable, Sendable {
  /// Changed lines with up to `context` unchanged lines around them; empty when nothing changed.
  public let hunks: [Hunk]

  public init(from base: Flow, to patched: Flow, context: Int = 3) {
    self.init(base: base.yaml, patched: patched.yaml, context: context)
  }

  /// From canonical texts: a heal proposal keeps its base as text (D23).
  public init(base: String, patched: String, context: Int = 3) {
    hunks = Self.hunks(Self.edits(base.lines, patched.lines), context: context)
  }

  public var isEmpty: Bool { hunks.isEmpty }

  /// As a unified diff of the file at `path` (relative to the repository), which `git apply`
  /// takes: how CI writes a proposal's `.patch` file (docs/07-healing.md).
  public func unified(path: String) -> String {
    guard !isEmpty else { return "" }
    let header = ["--- a/\(path)", "+++ b/\(path)"]
    return (header + hunks.flatMap(\.unifiedLines)).joined(separator: "\n") + "\n"
  }
}

extension FlowDiff {
  /// A run of changes and the unchanged lines around them.
  public struct Hunk: Hashable, Sendable {
    /// Where it starts in the base text, counting lines from 1.
    public let baseStart: Int
    /// Where it starts in the patched text, counting lines from 1.
    public let patchedStart: Int
    public let lines: [Line]

    public var baseCount: Int { lines.count { !$0.isAdded } }
    public var patchedCount: Int { lines.count { !$0.isRemoved } }

    /// `@@ -l,s +l,s @@`, where an empty side starts at the line before it.
    var unifiedLines: [String] {
      let base = "\(baseCount == 0 ? baseStart - 1 : baseStart),\(baseCount)"
      let patched = "\(patchedCount == 0 ? patchedStart - 1 : patchedStart),\(patchedCount)"
      return ["@@ -\(base) +\(patched) @@"] + lines.map(\.unified)
    }
  }

  public enum Line: Hashable, Sendable {
    case unchanged(String)
    case removed(String)
    case added(String)

    var isAdded: Bool { if case .added = self { true } else { false } }
    var isRemoved: Bool { if case .removed = self { true } else { false } }
    var isChange: Bool { isAdded || isRemoved }

    var unified: String {
      switch self {
      case .unchanged(let text): " " + text
      case .removed(let text): "-" + text
      case .added(let text): "+" + text
      }
    }
  }
}

extension FlowDiff {
  /// Every line of both texts in order, each with its line number in the base and the patched text
  /// (the one after it, for a line the other side doesn't have). A removal comes before the
  /// addition that takes its place.
  private static func edits(_ base: [String], _ patched: [String]) -> [(Line, Int, Int)] {
    let difference = patched.difference(from: base)
    let removed = Set(difference.removals.map(\.offset))
    let inserted = Set(difference.insertions.map(\.offset))
    var edits: [(Line, Int, Int)] = []
    var (old, new) = (0, 0)
    while old < base.count || new < patched.count {
      if old < base.count, removed.contains(old) {
        edits.append((.removed(base[old]), old + 1, new + 1))
        old += 1
      } else if new < patched.count, inserted.contains(new) {
        edits.append((.added(patched[new]), old + 1, new + 1))
        new += 1
      } else {
        edits.append((.unchanged(base[old]), old + 1, new + 1))
        old += 1
        new += 1
      }
    }
    return edits
  }

  /// Groups changes closer than twice `context` lines into one hunk, as `diff -u` does.
  private static func hunks(_ edits: [(Line, Int, Int)], context: Int) -> [Hunk] {
    let changes = edits.indices.filter { edits[$0].0.isChange }
    var ranges: [ClosedRange<Int>] = []
    for change in changes {
      let range = max(change - context, 0)...min(change + context, edits.count - 1)
      if let last = ranges.last, range.lowerBound <= last.upperBound + 1 {
        ranges[ranges.count - 1] = last.lowerBound...range.upperBound
      } else {
        ranges.append(range)
      }
    }
    return ranges.map { range in
      let (_, baseStart, patchedStart) = edits[range.lowerBound]
      return Hunk(
        baseStart: baseStart, patchedStart: patchedStart, lines: edits[range].map(\.0))
    }
  }
}

extension CollectionDifference.Change {
  fileprivate var offset: Int {
    switch self {
    case .insert(let offset, _, _), .remove(let offset, _, _): offset
    }
  }
}

extension String {
  /// Its lines, without the newline that ends the last one.
  fileprivate var lines: [String] {
    var lines = split(separator: "\n", omittingEmptySubsequences: false).map(String.init)
    if lines.last == "" { lines.removeLast() }
    return lines
  }
}
