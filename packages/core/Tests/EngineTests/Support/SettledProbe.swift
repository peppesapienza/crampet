import Foundation

@testable import CrampetPersistence

/// The lock's state once a process being forked elsewhere in the test process lets go of its copy
/// of the descriptor: until it execs, a forked child holds one, and the lock reads `held`.
func settledProbe(at url: URL) async -> SessionLock.State {
  var state = SessionLock.probe(at: url)
  for _ in 0..<150 where state == .held {
    try? await Task.sleep(for: .milliseconds(20))
    state = SessionLock.probe(at: url)
  }
  return state
}
