import CrampetAgentFeed
import CrampetDesignSystem
import CrampetWorkspace
import SwiftUI

/// One action's picture of the screen it left: where to find it and what to call it.
struct ActionScreen: Identifiable {
  let path: String
  let url: URL?
  let action: AuthoringViewState.Action

  var id: String { path }
}

extension [AuthoringViewState.Step] {
  /// The pictures of the screens these steps' actions left, in order.
  func screens(in found: [String: URL]) -> [ActionScreen] {
    compactMap { step in
      guard case .action(let action, let screen?) = step else { return nil }
      return ActionScreen(path: screen, url: found[screen], action: action)
    }
  }
}

/// The screens a run of steps left, as a row of thumbnails under them; each opens larger.
struct ScreenStrip: View {
  let screens: [ActionScreen]

  var body: some View {
    ScrollView(.horizontal) {
      HStack(alignment: .top, spacing: Space.sm) {
        ForEach(screens) { ScreenThumbnail(screen: $0) }
      }
      .padding(.vertical, Space.xxs)
    }
    .scrollIndicators(.never)
    .padding(.bottom, Space.xs)
  }
}

private struct ScreenThumbnail: View {
  let screen: ActionScreen
  @State private var isOpen = false

  static let width: CGFloat = 64

  var body: some View {
    Button {
      isOpen = true
    } label: {
      ScreenPicture(url: screen.url).frame(width: Self.width)
    }
    .buttonStyle(.plain)
    .help(Text("After: \(screen.action.title). Click to enlarge."))
    .accessibilityLabel(Text("The screen after: \(screen.action.title)"))
    .popover(isPresented: $isOpen, arrowEdge: .trailing) {
      ScreenDetail(screen: screen).padding(Space.lg)
    }
  }
}

/// A screen at a size to read, with the action that left it.
struct ScreenDetail: View {
  let screen: ActionScreen

  var body: some View {
    VStack(alignment: .leading, spacing: Space.md) {
      TraceLine(
        screen.action.title, systemImage: screen.action.systemImage, detail: screen.action.note,
        status: screen.action.status)
      ScreenPicture(url: screen.url).frame(width: 300)
      if let url = screen.url {
        HStack(spacing: Space.sm) {
          Button("Open", systemImage: "arrow.up.forward.app") { NSWorkspace.shared.open(url) }
          Button("Show in Finder", systemImage: "folder") {
            NSWorkspace.shared.activateFileViewerSelecting([url])
          }
        }
        .buttonStyle(.crampet(.secondary))
      }
    }
    .frame(width: 300)
  }
}

/// A screen's picture, or the glass's shape until its file is found.
private struct ScreenPicture: View {
  let url: URL?

  var body: some View {
    if let url {
      EvidenceImage(url: url)
    } else {
      RoundedRectangle(cornerRadius: Radius.control).fill(.raised).aspectRatio(
        DeviceFrame.defaultAspectRatio, contentMode: .fit)
    }
  }
}
