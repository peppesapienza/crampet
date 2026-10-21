import Foundation
import Synchronization

/// A one-shot "process exited with code" event that any number of tasks can await.
///
/// Uses a `Mutex` because waiters can register and time out from any task, and the code is read
/// synchronously (`isRunning`); the lock only guards the code and the waiter table.
final class ExitSignal: Sendable {
  private struct Waiter {
    let continuation: CheckedContinuation<Int32?, Never>
    var timer: Task<Void, Never>?
  }

  private struct State {
    var code: Int32?
    var waiters: [UUID: Waiter] = [:]
  }

  private let state = Mutex(State())

  var code: Int32? { state.withLock { $0.code } }

  /// Records the exit code and resumes every waiter. Later calls are ignored.
  func finish(_ code: Int32) {
    let waiters = state.withLock { state in
      guard state.code == nil else { return [Waiter]() }
      state.code = code
      defer { state.waiters = [:] }
      return Array(state.waiters.values)
    }
    for waiter in waiters {
      waiter.timer?.cancel()
      waiter.continuation.resume(returning: code)
    }
  }

  /// Waits until `finish`; not cancellable.
  func wait() async -> Int32 {
    // Never nil: with neither a timeout nor cancellation only `finish` resumes the waiter.
    await register(id: UUID(), timeout: nil)!
  }

  /// Waits until `finish`, the timeout (if any) or, when `cancellable`, task cancellation;
  /// `nil` for the latter two.
  func wait(timeout: Duration?, cancellable: Bool) async -> Int32? {
    guard cancellable else { return await register(id: UUID(), timeout: timeout) }
    let id = UUID()
    return await withTaskCancellationHandler {
      await register(id: id, timeout: timeout, cancellable: true)
    } onCancel: {
      resume(id, with: nil)
    }
  }

  private func register(id: UUID, timeout: Duration?, cancellable: Bool = false) async -> Int32? {
    await withCheckedContinuation { continuation in
      let immediate: Int32?? = state.withLock { state in
        if let code = state.code { return .some(code) }
        if cancellable, Task.isCancelled { return .some(nil) }
        state.waiters[id] = Waiter(continuation: continuation)
        return .none
      }
      if let immediate {
        continuation.resume(returning: immediate)
        return
      }
      guard let timeout else { return }
      // Has to fire while the waiter is suspended in this continuation.
      let timer = Task { [weak self] in
        guard (try? await Task.sleep(for: timeout)) != nil else { return }
        self?.resume(id, with: nil)
      }
      state.withLock { state in
        if state.waiters[id] != nil {
          state.waiters[id]?.timer = timer
        } else {
          timer.cancel()
        }
      }
    }
  }

  private func resume(_ id: UUID, with code: Int32?) {
    let waiter = state.withLock { $0.waiters.removeValue(forKey: id) }
    waiter?.timer?.cancel()
    waiter?.continuation.resume(returning: code)
  }
}
