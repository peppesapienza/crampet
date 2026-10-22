import CrampetAgents
import CrampetPrimitives
import Synchronization

/// An `APIKeyStore` that keeps the key in memory, so tests never touch the Keychain.
final class MemoryAPIKeyStore: APIKeyStore {
  private struct State {
    var key: String?
    var reads = 0
  }

  private let state: Mutex<State>

  init(_ key: String? = nil) {
    state = Mutex(State(key: key))
  }

  /// How many times the key was asked for.
  var reads: Int { state.withLock(\.reads) }

  func key() throws -> String? {
    state.withLock {
      $0.reads += 1
      return $0.key
    }
  }

  func save(_ key: String) throws { state.withLock { $0.key = key } }
  func remove() throws { state.withLock { $0.key = nil } }
}

/// A Keychain that refuses every read, as a locked one or a denied prompt does.
struct FailingAPIKeyStore: APIKeyStore {
  func key() throws -> String? {
    throw CrampetError(code: .storageFailed, message: "The Keychain is locked")
  }
  func save(_ key: String) throws {
    throw CrampetError(code: .storageFailed, message: "The Keychain is locked")
  }
  func remove() throws {}
}
