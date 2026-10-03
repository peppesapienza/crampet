import Foundation

/// A screen recording in progress. The file is complete only after `stop()` returns.
public protocol DeviceRecording: Sendable {
  var file: URL { get }

  /// Stops recording and finalises the file. Throws if the file wasn't written.
  func stop() async throws
}
