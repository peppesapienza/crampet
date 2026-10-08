import CrampetDevice
import CrampetPrimitives

/// A fake `UIDriver` that only shows screens, acts on elements and hides the keyboard; the rest of
/// the port throws `UNSUPPORTED`.
protocol ScreenOnlyDriver: UIDriver {}

extension ScreenOnlyDriver {
  func health() async throws -> UIDriverHealth { throw unsupported("health") }
  func appState(of appID: String) async throws -> AppState { throw unsupported("appState") }
  func activate(_ appID: String) async throws -> AppState { throw unsupported("activate") }
  func swipe(from start: Point, to end: Point, duration: Duration) async throws {
    throw unsupported("swipe")
  }
  func alert(in appID: String, timeout: Duration) async throws -> DeviceAlert? {
    throw unsupported("alert")
  }
  func handleAlert(_ action: DeviceAlert.Action, in appID: String, timeout: Duration) async throws
    -> DeviceAlert
  { throw unsupported("handleAlert") }
  func pressButton(_ button: DeviceButton) async throws { throw unsupported("pressButton") }

  private func unsupported(_ call: String) -> CrampetError {
    CrampetError(code: .unsupported, message: "\(Self.self) has no \(call)")
  }
}
