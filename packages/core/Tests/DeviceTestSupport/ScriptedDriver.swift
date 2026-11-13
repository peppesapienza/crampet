import CrampetDevice
import CrampetPrimitives
import Foundation
import Synchronization

/// Shows `screens[0]` until the first action, then each next screen in turn; records actions.
package final class ScriptedDriver: ScreenOnlyDriver {
  /// An element of a scripted screen; `Snapshot(stacking:)` places it unless it has a `frame`.
  package struct Element: Sendable {
    package let role: Role
    package let nativeType: String
    package var identifier: String?
    package var label: String?
    package var placeholder: String?
    package var frame: Rect?

    package init(
      _ role: Role, _ nativeType: String, identifier: String? = nil, label: String? = nil,
      placeholder: String? = nil, frame: Rect? = nil
    ) {
      self.role = role
      self.nativeType = nativeType
      self.identifier = identifier
      self.label = label
      self.placeholder = placeholder
      self.frame = frame
    }
  }

  private struct State {
    var screen = 0
    var actions: [String] = []
    var snapshots: [Bool] = []
  }

  private let screens: [[Element]]
  private let system: [Element]
  private let systemFromScreen: Int
  private let state = Mutex(State())

  /// `system` shows over every screen from `systemFromScreen` on.
  package init(screens: [[Element]], system: [Element] = [], systemFromScreen: Int = 0) {
    self.screens = screens
    self.system = system
    self.systemFromScreen = systemFromScreen
  }

  /// Each action as `<action> <query> expected <frame>`, in order.
  package var actions: [String] { state.withLock { $0.actions } }
  /// Whether each snapshot was asked with its system surfaces, in order.
  package var snapshots: [Bool] { state.withLock { $0.snapshots } }

  package func snapshot(of appID: String, generation: Int, includingSystemSurfaces: Bool)
    async throws
    -> Snapshot
  {
    let screen = state.withLock { state in
      state.snapshots.append(includingSystemSurfaces)
      return min(state.screen, screens.count - 1)
    }
    return Snapshot(
      stacking: screens[screen],
      system: includingSystemSurfaces && screen >= systemFromScreen ? system : [],
      generation: generation)
  }

  package func act(
    _ action: ElementAction, on target: ElementTarget, in appID: String, timeout: Duration
  ) async throws -> ActionOutcome {
    guard case .element(let query, let frame) = target else { throw CancellationError() }
    let verb =
      switch action {
      case .typeText(let text, let replace): "type \"\(text)\"\(replace ? " (replace)" : "")"
      default: "\(action)"
      }
    let expected = frame.map { " expected (\($0.x), \($0.y), \($0.width), \($0.height))" } ?? ""
    state.withLock {
      $0.actions.append("\(verb) \(query)\(expected)")
      $0.screen += 1
    }
    return ActionOutcome(method: .element, resolvedFrame: frame, matches: 1)
  }

  package func hideKeyboard(in appID: String) async throws {}
}

extension Snapshot {
  /// App `"app"` on a 400×800 screen with `elements` stacked 40 points apart (unless they have a
  /// frame), refs numbered in pre-order from e1 (the application).
  package init(
    stacking elements: [ScriptedDriver.Element], system: [ScriptedDriver.Element] = [],
    generation: Int = 1
  ) {
    var next = 2  // e1 is the application.
    func ref() -> ElementRef {
      defer { next += 1 }
      return ElementRef(next)
    }
    func node(_ element: ScriptedDriver.Element, at index: Int) -> ElementNode {
      ElementNode(
        ref: ref(), role: element.role, nativeType: element.nativeType,
        identifier: element.identifier, label: element.label,
        text: element.role == .staticText ? element.label : nil,
        placeholder: element.placeholder,
        frame: element.frame ?? Rect(x: 0, y: Double(index) * 40, width: 100, height: 40))
    }
    let children = elements.enumerated().map { node($1, at: $0) }
    self.init(
      app: children, system: system.enumerated().map { node($1, at: $0) },
      generation: generation)
  }

  /// App `"app"` on a 400×800 screen with `children` under the application, e1.
  package init(app children: [ElementNode], system: [ElementNode] = [], generation: Int = 1) {
    let root = ElementNode(
      ref: ElementRef(1), role: .application, nativeType: "Application",
      frame: Rect(x: 0, y: 0, width: 400, height: 800), children: children)
    self.init(
      generation: generation, appID: "app", root: root, system: system,
      screen: Size(width: 400, height: 800), takenAt: .now)
  }
}

extension DeviceSession {
  /// A session on app `"app"` that polls every 10 ms, so tests settle quickly.
  package init(_ driver: some UIDriver, settleTimeout: Duration = .seconds(2)) {
    self.init(
      appID: "app", driver: driver, settleTimeout: settleTimeout, pollInterval: .milliseconds(10))
  }
}
