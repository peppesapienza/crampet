import AppKit
import CrampetDesignSystem
import CrampetWorkspace
import SwiftUI

/// The chosen file of a session's evidence, in the window's inspector: its step, a preview fit
/// for its kind, and what to do with it.
struct EvidenceInspectorSection: View {
  let model: EvidenceModel

  var body: some View {
    InspectorSection("Evidence") {
      if let item = model.selected {
        VStack(alignment: .leading, spacing: Space.xxs) {
          if let intent = item.intent { Text(intent).foregroundStyle(.ink) }
          Text([item.flowID?.rawValue, item.stepTitle].compactMap(\.self).joined(separator: " · "))
            .font(.code)
            .foregroundStyle(.inkSubtle)
        }
        LabeledContent("File") {
          CopyableValue(item.url.path(percentEncoded: false), shown: item.name)
        }
        LabeledContent("Size") { item.size.monospacedDigit() }
        preview(of: item)
        HStack {
          Button("Quick Look", systemImage: "eye") { model.toggleQuickLook() }
          Button("Show in Finder", systemImage: "folder") { item.revealInFinder() }
        }
        .buttonStyle(.crampet(.secondary))
      } else {
        Text("Choose a file to preview it.").foregroundStyle(.inkSubtle)
      }
    }
  }

  @ViewBuilder private func preview(of item: EvidenceItem) -> some View {
    switch model.preview {
    case .snapshot(let snapshot):
      snapshot.wireframe.frame(maxWidth: .infinity, maxHeight: 420)
      if let marked = snapshot.elements.first(where: { $0.mark != nil }) {
        LabeledContent(marked.mark == .matched ? "Matched" : "Nearest") {
          Text(marked.title).font(.code)
        }
      }
      DisclosureGroup("Elements (\(snapshot.elements.count))") {
        LazyVStack(alignment: .leading, spacing: Space.xxs) {
          ForEach(snapshot.elements) { $0.treeLine }
        }
      }
    case .screenshot:
      EvidenceImage(url: item.url).frame(maxWidth: .infinity, maxHeight: 420)
    case .log(let lines):
      ScrollView {
        Text(lines.joined(separator: "\n"))
          .font(.caption.monospaced())
          .foregroundStyle(.inkMuted)
          .textSelection(.enabled)
          .frame(maxWidth: .infinity, alignment: .leading)
      }
      .defaultScrollAnchor(.bottom)
      .frame(height: 260)
      Text("Its last \(lines.count) lines, secrets redacted.")
        .font(.caption)
        .foregroundStyle(.inkSubtle)
    case .file:
      Text("Quick Look shows this file.").foregroundStyle(.inkSubtle)
    case .failed(let message):
      Text(message).foregroundStyle(.fail).textSelection(.enabled)
    case nil:
      ProgressView().frame(maxWidth: .infinity)
    }
  }
}
