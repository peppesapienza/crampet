import CrampetDevice
import CrampetDeviceTestSupport
import CrampetPrimitives
import Foundation
import Synchronization

/// A fake `UIDriver` for the navigation tools: shows `screens` in turn, moving to the next on every
/// action, swipe, alert answer or back press (or on every snapshot, with `advancingOnSnapshot`), and
/// records what it was asked.
final class NavigationDriver: ScreenOnlyDriver {
  private struct State {
    var screen = 0
    var calls: [String] = []
    var swipes: [(start: Point, end: Point)] = []
  }

  private let screens: [@Sendable (_ generation: Int) -> Snapshot]
  private let advancesOnSnapshot: Bool
  private let hasHardwareBack: Bool
  private let state = Mutex(State())

  init(
    screens: [[ScriptedDriver.Element]], advancingOnSnapshot: Bool = false,
    hasHardwareBack: Bool = false
  ) {
    self.screens = screens.map { elements in { Snapshot(stacking: elements, generation: $0) } }
    self.advancesOnSnapshot = advancingOnSnapshot
    self.hasHardwareBack = hasHardwareBack
  }

  /// Screens with nested elements, as the children of the application.
  init(trees: [[ElementNode]]) {
    self.screens = trees.map { children in { Snapshot(app: children, generation: $0) } }
    self.advancesOnSnapshot = false
    self.hasHardwareBack = false
  }

  var calls: [String] { state.withLock { $0.calls } }
  var swipes: [(start: Point, end: Point)] { state.withLock { $0.swipes } }

  func snapshot(of appID: String, generation: Int) async throws -> Snapshot {
    let screen = state.withLock { state in
      defer { if advancesOnSnapshot { state.screen += 1 } }
      return min(state.screen, screens.count - 1)
    }
    return screens[screen](generation)
  }

  func appState(of appID: String) async throws -> AppState { .foreground }

  func act(
    _ action: ElementAction, on target: ElementTarget, in appID: String, timeout: Duration
  ) async throws -> ActionOutcome {
    guard case .element(let query, let frame) = target else { throw CancellationError() }
    record("\(action) \(query)")
    return ActionOutcome(method: .element, resolvedFrame: frame, matches: 1)
  }

  func swipe(from start: Point, to end: Point, duration: Duration) async throws {
    state.withLock { $0.swipes.append((start, end)) }
    record("swipe")
  }

  func handleAlert(_ action: DeviceAlert.Action, in appID: String, timeout: Duration)
    async throws -> DeviceAlert
  {
    record("alert \(action)")
    return DeviceAlert(title: "Allow?", message: nil, buttons: ["Don't Allow", "Allow"])
  }

  func pressButton(_ button: DeviceButton) async throws {
    guard hasHardwareBack, button == .back else {
      throw CrampetError(code: .unsupported, message: "No \(button) button")
    }
    record("press \(button)")
  }

  func hideKeyboard(in appID: String) async throws {}

  func screenFrame(scale: Double) async throws -> DeviceFrame {
    record("screenshot \(scale)", advancing: false)
    return DeviceFrame(
      jpeg: Data([0xFF, 0xD8, 0xFF, 0xD9]), size: Size(width: 200, height: 400), capturedAt: .now)
  }

  private func record(_ call: String, advancing: Bool = true) {
    state.withLock {
      $0.calls.append(call)
      if advancing { $0.screen += 1 }
    }
  }
}
