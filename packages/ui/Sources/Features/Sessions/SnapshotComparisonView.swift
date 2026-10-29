import CrampetDesignSystem
import CrampetWorkspace
import SwiftUI

/// Where a flow stopped beside the same step in its last green run, and which elements one has
/// that the other doesn't: what triage compares (07-healing).
struct SnapshotComparisonView: View {
  let comparison: EvidenceModel.Comparison
  let name: String
  @Environment(\.dismiss) private var dismiss

  var body: some View {
    VStack(alignment: .leading, spacing: Space.lg) {
      VStack(alignment: .leading, spacing: Space.xxs) {
        Text("\(name) · \(comparison.step.description)").font(.title2.weight(.semibold))
        Text("This run against the last one that passed the flow")
          .font(.callout)
          .foregroundStyle(.inkSubtle)
      }
      HStack(alignment: .top, spacing: Space.xl) {
        screen(
          comparison.green,
          caption: Text(
            "Passed \(comparison.lastGreen.finishedAt, format: .relative(presentation: .named))"))
        screen(comparison.failing, caption: Text("Stopped here"))
        changes.frame(maxWidth: .infinity, alignment: .leading)
      }
      HStack {
        Spacer()
        Button("Done") { dismiss() }
          .buttonStyle(.crampet(.primary))
          .keyboardShortcut(.defaultAction)
      }
    }
    .padding(Space.xl)
    .frame(minWidth: 760, minHeight: 520)
    .background(.canvas)
  }

  private func screen(_ preview: SnapshotPreview, caption: Text) -> some View {
    VStack(spacing: Space.sm) {
      preview.wireframe.frame(width: 200)
      caption.font(.callout).foregroundStyle(.inkSubtle)
    }
  }

  private var changes: some View {
    let (removed, added) = comparison.changes
    return Panel {
      VStack(alignment: .leading, spacing: Space.sm) {
        Text("What Changed").font(.headline)
        if removed.isEmpty && added.isEmpty {
          Text("The same elements, by role and name.").font(.callout).foregroundStyle(.inkSubtle)
        }
        ForEach(removed) { element in
          Text("− \(element.title)").font(.code).foregroundStyle(.fail)
        }
        ForEach(added) { element in
          Text("+ \(element.title)").font(.code).foregroundStyle(.pass)
        }
      }
      .textSelection(.enabled)
    }
  }
}
