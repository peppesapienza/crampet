import AppKit
import CrampetDesignSystem
import CrampetExecution
import CrampetWorkspace
import SwiftUI

extension EvidenceItem.Kind {
  var title: String {
    switch self {
    case .snapshot: String(localized: "Snapshots")
    case .screenshot: String(localized: "Screenshots")
    case .log: String(localized: "Logs")
    case .crashReport: String(localized: "Crash Reports")
    case .other: String(localized: "Other")
    }
  }

  var systemImage: String {
    switch self {
    case .snapshot: "list.bullet.indent"
    case .screenshot: "photo"
    case .log: "terminal"
    case .crashReport: "exclamationmark.octagon"
    case .other: "doc"
    }
  }
}

extension EvidenceItem {
  /// `s3`, `s1 › s3` for a called flow's step, or nothing for the session's own files.
  var stepTitle: String? {
    step.map { $0.ids.map(\.rawValue).joined(separator: " › ") }
  }

  var size: Text {
    Text(Int64(bytes), format: .byteCount(style: .file))
  }

  func revealInFinder() {
    NSWorkspace.shared.activateFileViewerSelecting([url])
  }

  func copyPath() {
    NSPasteboard.general.clearContents()
    NSPasteboard.general.setString(url.path(percentEncoded: false), forType: .string)
  }
}

extension SelectorMatcher.Likeness {
  /// `label contains it`, as "Where it stopped" says why an element is near.
  var title: String {
    let key = key?.rawValue ?? "role"
    return switch kind {
    case .equal: "same \(key)"
    case .contains: "\(key) contains it"
    case .containedIn: "\(key) is part of it"
    case .sharesWord: "\(key) shares a word"
    case .role: "same role"
    }
  }
}

extension SnapshotPreview {
  /// The boxes the wireframe draws: elements with a name, a mark or a surface of their own, so
  /// the layout reads without every container's outline.
  @MainActor var wireframe: SnapshotWireframe {
    let boxes = elements.compactMap { element -> SnapshotWireframe.Box? in
      let isSurface = element.role == .alert || element.role == .sheet
      guard element.name != nil || element.mark != nil || isSurface else { return nil }
      return SnapshotWireframe.Box(
        id: element.id,
        frame: CGRect(
          x: element.frame.x, y: element.frame.y, width: element.frame.width,
          height: element.frame.height),
        label: isSurface ? nil : element.isKey ? element.name : element.title,
        shortLabel: isSurface ? nil : element.name.map { "\"\($0)\"" },
        emphasis: element.mark.emphasis, isSurface: isSurface)
    }
    return SnapshotWireframe(
      screen: CGSize(width: screen.width, height: screen.height), boxes: boxes)
  }
}

extension SnapshotPreview.Mark? {
  fileprivate var emphasis: SnapshotWireframe.Emphasis {
    switch self {
    case .matched: .matched
    case .nearest: .nearest
    case nil: .plain
    }
  }
}

extension SnapshotPreview.Element {
  /// The tree's line for it: indented, its role in the accent, its mark's colour behind.
  var treeLine: some View {
    HStack(spacing: Space.xs) {
      Text(role.rawValue).foregroundStyle(.glacier)
      if let name { Text("\"\(name)\"").foregroundStyle(.ink) }
      if let identifier, identifier != name {
        Text("#\(identifier)").foregroundStyle(.inkSubtle)
      }
    }
    .font(.caption.monospaced())
    .lineLimit(1)
    .padding(.leading, CGFloat(depth) * Space.md)
    .padding(.horizontal, Space.xs)
    .frame(maxWidth: .infinity, alignment: .leading)
    .background(
      mark == .matched ? Color.glacier.wash : mark == .nearest ? Color.attention.wash : .clear,
      in: .rect(cornerRadius: Radius.badge))
  }
}
