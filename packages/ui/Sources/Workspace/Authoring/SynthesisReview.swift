import CrampetEngine
import CrampetFlows

/// What the Synthesiser pass changed in the draft written from the walk, for the person to read
/// before the flow is verified and saved: its steps by id (the pass keeps ids, `ReviewPatch`), and
/// the text's lines.
public struct SynthesisReview: Equatable, Sendable {
  public struct Change: Equatable, Sendable, Identifiable {
    public enum Kind: Equatable, Sendable {
      /// Only a check can be added.
      case added
      /// A detour the Operator took, pruned.
      case removed
      /// `fields` by their key in a flow file: `intent`, `optional`, `note`, `timeoutMs`, and
      /// the action's own key for its target.
      case changed(fields: [String])
    }

    public let id: String
    public let kind: Kind
    /// The step's intent: the reviewed one, or the removed step's.
    public let intent: String
    /// The intent it had, when the pass rewrote it.
    public let was: String?
    /// The action's key in a flow file: `tapOn`, `assertVisible`.
    public let action: String
  }

  /// In the reviewed flow's order, a removed step where it was.
  public let changes: [Change]
  /// The flow's own fields the pass changed: `name`, `intent`.
  public let flowFields: [String]
  public let diff: FlowDiff

  /// Whether the pass kept the draft as it was.
  public var isEmpty: Bool { diff.isEmpty }

  public var added: Int { changes.count { $0.kind == .added } }
  public var removed: Int { changes.count { $0.kind == .removed } }
  public var changed: Int { changes.count { if case .changed = $0.kind { true } else { false } } }

  /// Between two canonical texts; by line alone when either doesn't read as a flow.
  public init(from deterministic: String, to reviewed: String) {
    diff = FlowDiff(base: deterministic, patched: reviewed)
    guard let before = try? Flow(yaml: deterministic), let after = try? Flow(yaml: reviewed)
    else {
      changes = []
      flowFields = []
      return
    }
    flowFields = [
      before.name != after.name ? "name" : nil, before.intent != after.intent ? "intent" : nil,
    ].compactMap(\.self)
    // The pass doesn't reorder the steps it keeps, so the two lists merge in one walk.
    var changes: [Change] = []
    var unread = before.steps[...]
    for step in after.steps {
      guard let old = before[step: step.id] else {
        changes.append(Change(step, .added))
        continue
      }
      while let next = unread.popFirst(), next.id != step.id {
        changes.append(Change(next, .removed))
      }
      let fields = step.changedFields(from: old)
      if !fields.isEmpty {
        changes.append(
          Change(step, .changed(fields: fields), was: old.intent != step.intent ? old.intent : nil))
      }
    }
    changes += unread.map { Change($0, .removed) }
    self.changes = changes
  }
}

extension SynthesisReview.Change {
  fileprivate init(_ step: Step, _ kind: Kind, was: String? = nil) {
    self.init(
      id: step.id.rawValue, kind: kind, intent: step.intent, was: was,
      action: step.action.kind.rawValue)
  }
}

extension Step {
  fileprivate func changedFields(from old: Step) -> [String] {
    [
      intent != old.intent ? "intent" : nil,
      action != old.action ? action.kind.rawValue : nil,
      isOptional != old.isOptional ? "optional" : nil,
      timeout != old.timeout ? "timeoutMs" : nil,
      isLocked != old.isLocked ? "locked" : nil,
      note != old.note ? "note" : nil,
    ].compactMap(\.self)
  }
}
