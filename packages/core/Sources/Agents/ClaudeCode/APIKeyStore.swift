import CrampetPrimitives
import Foundation
import Security

/// Where the app keeps the Anthropic API key agents authenticate with when the agent variables
/// have no `ANTHROPIC_API_KEY` (ADR-0012). Faked in tests.
public protocol APIKeyStore: Sendable {
  /// - Returns: The saved key, or `nil` when there's none.
  /// - Throws: `STORAGE_FAILED` when the store can't be read.
  func key() throws -> String?
  /// Replaces the saved key.
  ///
  /// - Throws: `STORAGE_FAILED` when the store can't be written.
  func save(_ key: String) throws
  /// Forgets the saved key; a store that has none is fine.
  ///
  /// - Throws: `STORAGE_FAILED` when the store can't be written.
  func remove() throws
}

/// Where the values of agent variables set as secrets are kept (ADR-0017), by variable name.
/// Faked in tests.
public protocol AgentSecretStore: Sendable {
  /// - Throws: `STORAGE_FAILED` when the store can't be read.
  func value(of name: String) throws -> String?
  /// - Throws: `STORAGE_FAILED` when the store can't be written.
  func save(_ value: String, as name: String) throws
  /// A name with no value is fine.
  ///
  /// - Throws: `STORAGE_FAILED` when the store can't be written.
  func remove(_ name: String) throws
}

/// The key as a generic password in the user's login Keychain. The app that saved it reads it back
/// without a prompt; another program (the CLI) is asked by macOS first.
public struct KeychainAPIKeyStore: APIKeyStore {
  public static let defaultService = "dev.crampet.anthropic-api-key"

  private let keychain: KeychainPasswords

  /// `service` is the Keychain item's, which tests change to keep out of the user's.
  public init(service: String = Self.defaultService) {
    keychain = KeychainPasswords(
      service: service, what: "the API key",
      hint: "Unlock the login Keychain, or set ANTHROPIC_API_KEY instead")
  }

  public func key() throws -> String? { try keychain.value(of: "default") }
  public func save(_ key: String) throws { try keychain.save(key, as: "default") }
  public func remove() throws { try keychain.remove("default") }
}

/// Each secret as a generic password in the login Keychain, its account the variable's name.
public struct KeychainAgentSecretStore: AgentSecretStore {
  public static let defaultService = "dev.crampet.agent-variable"

  private let keychain: KeychainPasswords

  /// `service` is the Keychain items', which tests change to keep out of the user's.
  public init(service: String = Self.defaultService) {
    keychain = KeychainPasswords(
      service: service, what: "an agent variable", hint: "Unlock the login Keychain, then try again"
    )
  }

  public func value(of name: String) throws -> String? { try keychain.value(of: name) }
  public func save(_ value: String, as name: String) throws { try keychain.save(value, as: name) }
  public func remove(_ name: String) throws { try keychain.remove(name) }
}

/// Generic passwords under one service, one per account.
private struct KeychainPasswords: Sendable {
  let service: String
  /// "the API key", for error messages.
  let what: String
  let hint: String

  func value(of account: String) throws -> String? {
    var query = item(account)
    query[kSecReturnData] = true
    query[kSecMatchLimit] = kSecMatchLimitOne
    var found: CFTypeRef?
    switch SecItemCopyMatching(query as CFDictionary, &found) {
    case errSecSuccess:
      return (found as? Data).flatMap { String(data: $0, encoding: .utf8) }
    case errSecItemNotFound:
      return nil
    case let status:
      throw failure("read", status)
    }
  }

  func save(_ value: String, as account: String) throws {
    let data = Data(value.utf8)
    switch SecItemUpdate(item(account) as CFDictionary, [kSecValueData: data] as CFDictionary) {
    case errSecSuccess:
      return
    case errSecItemNotFound:
      var new = item(account)
      new[kSecValueData] = data
      let status = SecItemAdd(new as CFDictionary, nil)
      guard status == errSecSuccess else { throw failure("save", status) }
    case let status:
      throw failure("save", status)
    }
  }

  func remove(_ account: String) throws {
    let status = SecItemDelete(item(account) as CFDictionary)
    guard status == errSecSuccess || status == errSecItemNotFound else {
      throw failure("remove", status)
    }
  }

  private func item(_ account: String) -> [CFString: Any] {
    [kSecClass: kSecClassGenericPassword, kSecAttrService: service, kSecAttrAccount: account]
  }

  private func failure(_ action: String, _ status: OSStatus) -> CrampetError {
    let reason = SecCopyErrorMessageString(status, nil) as String? ?? "status \(status)"
    return CrampetError(
      code: .storageFailed, message: "Can't \(action) \(what) in the Keychain: \(reason)",
      hint: hint)
  }
}
