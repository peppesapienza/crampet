import CrampetDevice
import CrampetPrimitives

/// A fake `UIDriver` that only shows screens, acts on elements and hides the keyboard; the rest of
/// the port throws `UNSUPPORTED`.
package protocol ScreenOnlyDriver: UIDriver {}

extension ScreenOnlyDriver {
  package func health() async throws -> UIDriverHealth { throw unsupported("health") }
  package func appState(of appID: String) async throws -> AppState {
    throw unsupported("appState")
  }
  package func activate(_ appID: String) async throws -> AppState { throw unsupported("activate") }
  package func swipe(from start: Point, to end: Point, duration: Duration) async throws {
    throw unsupported("swipe")
  }
  package func alert(in appID: String, timeout: Duration) async throws -> DeviceAlert? {
    throw unsupported("alert")
  }
  package func handleAlert(_ action: DeviceAlert.Action, in appID: String, timeout: Duration)
    async throws -> DeviceAlert
  { throw unsupported("handleAlert") }
  package func pressButton(_ button: DeviceButton) async throws {
    throw unsupported("pressButton")
  }

  private func unsupported(_ call: String) -> CrampetError {
    CrampetError(code: .unsupported, message: "\(Self.self) has no \(call)")
  }
}
