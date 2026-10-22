import CrampetAgents
import Synchronization

/// An `APIKeyStore` that keeps the key in memory, so tests never touch the Keychain.
final class MemoryAPIKeyStore: APIKeyStore {
  private let stored: Mutex<String?>

  init(_ key: String? = nil) {
    stored = Mutex(key)
  }

  func key() throws -> String? { stored.withLock(\.self) }
  func save(_ key: String) throws { stored.withLock { $0 = key } }
  func remove() throws { stored.withLock { $0 = nil } }
}
