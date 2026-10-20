import AppKit
import SwiftUI

extension View {
  /// Runs `action` when the window holding this view closes. `onDisappear` also fires when a
  /// window tab is hidden or the content is rebuilt, which isn't a window closing.
  func onWindowClose(perform action: @escaping @MainActor () -> Void) -> some View {
    background(WindowCloseReader(action: action))
  }
}

private struct WindowCloseReader: NSViewRepresentable {
  let action: @MainActor () -> Void

  func makeNSView(context: Context) -> ReaderView { ReaderView() }

  func updateNSView(_ view: ReaderView, context: Context) {
    view.action = action
  }

  final class ReaderView: NSView {
    var action: (@MainActor () -> Void)?
    private var observer: (any NSObjectProtocol)?

    override func viewDidMoveToWindow() {
      super.viewDidMoveToWindow()
      stopObserving()
      guard let window else { return }
      observer = NotificationCenter.default.addObserver(
        forName: NSWindow.willCloseNotification, object: window, queue: .main
      ) { [weak self] _ in
        MainActor.assumeIsolated {
          self?.action?()
          self?.stopObserving()
        }
      }
    }

    private func stopObserving() {
      if let observer { NotificationCenter.default.removeObserver(observer) }
      observer = nil
    }
  }
}
