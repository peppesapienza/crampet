import CrampetAgentFeed
import CrampetDesignSystem
import CrampetFlows
import CrampetWorkspace
import SwiftUI

/// What the Synthesiser pass changed in the draft written from the walk: each step it added,
/// removed or changed, then the flow's text as a diff, for the person to read before saving.
struct SynthesisReviewView: View {
  let review: SynthesisReview
  /// Its draft failed verification, and the deterministic one took its place.
  var isDropped = false

  var body: some View {
    Trace {
      TraceLine(
        review.isEmpty ? Text("Kept the draft as it was") : Text("Polished the draft"),
        systemImage: "wand.and.stars", detail: review.isEmpty ? nil : review.tally)
      if isDropped {
        TraceLine(
          Text("Its changes failed verification and were dropped"),
          systemImage: "arrow.uturn.backward", detail: Text("the walk's draft is verified instead"),
          status: .warning)
      }
      if !review.isEmpty {
        VStack(alignment: .leading, spacing: Space.xxs) {
          ForEach(review.flowFields, id: \.self) { field in
            ChangeRow(
              sign: "~", tint: .attention, id: nil,
              title: Text("Changed the flow's \(field)"), detail: nil)
          }
          ForEach(review.changes) { change in
            ChangeRow(change)
          }
        }
        .padding(.bottom, Space.xs)
        TraceDisclosure {
          TraceLine(
            Text("The flow's text"), systemImage: "doc.text.magnifyingglass",
            detail: Text("^[\(review.diff.changedLines) line](inflect: true) changed"))
        } content: {
          FlowDiffView(diff: review.diff)
        }
      }
    }
  }
}

extension SynthesisReview {
  /// `2 steps changed · 1 check added`, then the flow's own fields: `name changed`; nothing when
  /// only the text's layout differs.
  fileprivate var tally: Text? {
    let parts =
      [
        changed > 0 ? Text("^[\(changed) step](inflect: true) changed") : nil,
        added > 0 ? Text("^[\(added) check](inflect: true) added") : nil,
        removed > 0 ? Text("^[\(removed) step](inflect: true) removed") : nil,
      ].compactMap(\.self) + flowFields.map { Text("\($0) changed") }
    guard let first = parts.first else { return nil }
    return parts.dropFirst().reduce(first) { tally, part in Text("\(tally) · \(part)") }
  }
}

extension FlowDiff {
  /// A line replaced counts once: per hunk, the larger of the lines removed and added.
  fileprivate var changedLines: Int {
    hunks.reduce(0) { total, hunk in
      let removed = hunk.lines.count { if case .removed = $0 { true } else { false } }
      let added = hunk.lines.count { if case .added = $0 { true } else { false } }
      return total + max(removed, added)
    }
  }
}

/// One step the pass changed: a sign, its id, its intent and what changed.
private struct ChangeRow: View {
  let sign: String
  let tint: Color
  let id: String?
  let title: Text
  let detail: Text?

  init(sign: String, tint: Color, id: String?, title: Text, detail: Text?) {
    self.sign = sign
    self.tint = tint
    self.id = id
    self.title = title
    self.detail = detail
  }

  init(_ change: SynthesisReview.Change) {
    switch change.kind {
    case .added:
      self.init(
        sign: "+", tint: .pass, id: change.id, title: Text(change.intent),
        detail: Text("added · \(change.action)"))
    case .removed:
      self.init(
        sign: "−", tint: .fail, id: change.id, title: Text(change.intent).strikethrough(),
        detail: Text("removed · \(change.action)"))
    case .changed(let fields):
      // The intent shows as what it was; the other fields by their keys.
      let others = fields.filter { $0 != "intent" }.joined(separator: ", ")
      let detail =
        switch (change.was, others.isEmpty) {
        case (let was?, true): Text("was “\(was)”")
        case (let was?, false): Text("was “\(was)” · \(others)")
        case (nil, _): Text(others)
        }
      self.init(
        sign: "~", tint: .attention, id: change.id, title: Text(change.intent), detail: detail)
    }
  }

  var body: some View {
    HStack(alignment: .firstTextBaseline, spacing: Space.sm) {
      Text(sign)
        .font(.code.weight(.semibold))
        .foregroundStyle(tint)
        .frame(width: Space.lg)
      if let id {
        Text(id).font(.code).foregroundStyle(.inkSubtle)
      }
      title
        .foregroundStyle(.inkMuted)
        .lineLimit(1)
        .truncationMode(.tail)
      if let detail {
        detail
          .font(.caption)
          .foregroundStyle(.inkSubtle)
          .lineLimit(1)
          .layoutPriority(1)
      }
    }
    .font(.callout)
    .frame(minHeight: 22)
    .accessibilityElement(children: .combine)
  }
}

/// A flow's text as a unified diff: removed lines red, added green, each hunk after a rule.
struct FlowDiffView: View {
  let diff: FlowDiff

  var body: some View {
    VStack(alignment: .leading, spacing: 0) {
      ForEach(Array(diff.hunks.enumerated()), id: \.offset) { index, hunk in
        if index > 0 { HairlineDivider().padding(.vertical, Space.xs) }
        ForEach(Array(hunk.lines.enumerated()), id: \.offset) { _, line in
          DiffLine(line: line)
        }
      }
    }
    .font(.code)
    .textSelection(.enabled)
    .padding(.vertical, Space.sm)
    .frame(maxWidth: .infinity, alignment: .leading)
    .background(.raised, in: .rect(cornerRadius: Radius.control, style: .continuous))
    .padding(.bottom, Space.xs)
  }
}

private struct DiffLine: View {
  let line: FlowDiff.Line

  var body: some View {
    let (sign, text, tint): (String, String, Color?) =
      switch line {
      case .unchanged(let text): (" ", text, nil)
      case .removed(let text): ("−", text, .fail)
      case .added(let text): ("+", text, .pass)
      }
    HStack(spacing: Space.sm) {
      Text(sign).foregroundStyle(tint ?? .inkSubtle).frame(width: Space.sm)
      Text(text.isEmpty ? " " : text).foregroundStyle(tint == nil ? Color.inkMuted : .ink)
    }
    .padding(.horizontal, Space.md)
    .frame(maxWidth: .infinity, alignment: .leading)
    .background(tint?.opacity(0.12) ?? .clear)
  }
}
