import Foundation

/// Runs file work that can take seconds (deleting a DerivedData, hashing a large app) on a
/// dispatch queue. On the cooperative pool it would hold one of its few threads, one per core,
/// and stall every other task meanwhile.
enum BlockingWork {
  /// Runs `work` on the global queue of `qos` and returns its result: `.userInitiated` for work a
  /// caller waits on, `.utility` for cleanup. Not cancellable: `work` runs to the end.
  static func run<T: Sendable>(
    _ qos: DispatchQoS.QoSClass = .userInitiated, _ work: @escaping @Sendable () throws -> T
  ) async throws -> T {
    try await withCheckedThrowingContinuation { continuation in
      DispatchQueue.global(qos: qos).async { continuation.resume(with: Result { try work() }) }
    }
  }
}
