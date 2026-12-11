import Foundation

/// Launch-time environment the host passes to the driver. The host sets them with xcodebuild's
/// `TEST_RUNNER_` prefix (`TEST_RUNNER_CRAMPET_DRIVER_PORT`), which xcodebuild strips before handing
/// them to the test runner.
public enum DriverEnvironment {
  /// The loopback port the driver serves on.
  public static let port = "CRAMPET_DRIVER_PORT"
  /// The bearer token every request must carry in `Authorization`.
  public static let token = "CRAMPET_DRIVER_TOKEN"
}

extension JSONEncoder {
  /// A fresh encoder for the driver wire format (sorted keys, so bodies are stable).
  public static var driver: JSONEncoder {
    let encoder = JSONEncoder()
    encoder.outputFormatting = [.sortedKeys]
    return encoder
  }
}

extension JSONDecoder {
  /// A fresh decoder for the driver wire format.
  public static var driver: JSONDecoder {
    JSONDecoder()
  }
}
