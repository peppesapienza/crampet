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

/// An `AgentSecretStore` in memory.
final class MemoryAgentSecretStore: AgentSecretStore {
  private let values = Mutex<[String: String]>([:])
  private let readCount = Mutex(0)
  /// Every read throws, as a locked Keychain or a denied prompt does.
  let isLocked: Bool

  init(_ values: [String: String] = [:], isLocked: Bool = false) {
    self.values.withLock { $0 = values }
    self.isLocked = isLocked
  }

  var stored: [String: String] { values.withLock(\.self) }
  var reads: Int { readCount.withLock(\.self) }

  func value(of name: String) throws -> String? {
    readCount.withLock { $0 += 1 }
    if isLocked { throw CrampetError(code: .storageFailed, message: "The Keychain is locked") }
    return values.withLock { $0[name] }
  }
  func save(_ value: String, as name: String) throws { values.withLock { $0[name] = value } }
  func remove(_ name: String) throws { _ = values.withLock { $0.removeValue(forKey: name) } }
}

/// A login shell exporting `variables`, counting how often it's read afresh.
final class FakeLoginShell: LoginShellReading {
  private let state: Mutex<(variables: [String: String], refreshes: Int)>

  init(_ variables: [String: String] = [:]) {
    state = Mutex((variables, 0))
  }

  var refreshes: Int { state.withLock(\.refreshes) }

  func export(_ variables: [String: String]) { state.withLock { $0.variables = variables } }

  func agentVariables(refresh: Bool) async -> [String: String] {
    state.withLock {
      if refresh { $0.refreshes += 1 }
      return $0.variables
    }
  }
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
