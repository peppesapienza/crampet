import Foundation

/// Runs file work that can take seconds (deleting a DerivedData, hashing a large app) on its own
/// queue. On the cooperative pool it would hold one of its few threads, one per core, and stall
/// every other task meanwhile.
enum BlockingWork {
  private static let queue = DispatchQueue(
    label: "dev.crampet.device-ios.blocking-work", qos: .utility, attributes: .concurrent)

  /// Runs `work` on the queue and returns its result. Not cancellable: `work` runs to the end.
  static func run<T: Sendable>(_ work: @escaping @Sendable () throws -> T) async throws -> T {
    try await withCheckedThrowingContinuation { continuation in
      queue.async { continuation.resume(with: Result { try work() }) }
    }
  }
}
