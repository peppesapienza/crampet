import CrampetPrimitives
import Foundation
import Security

/// Where the app keeps the Anthropic API key agents authenticate with when there's no
/// `ANTHROPIC_API_KEY` in the environment (ADR-0012). Faked in tests.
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

/// The key as a generic password in the user's login Keychain. The app that saved it reads it back
/// without a prompt; another program (the CLI) is asked by macOS first.
public struct KeychainAPIKeyStore: APIKeyStore {
  public static let defaultService = "dev.crampet.anthropic-api-key"

  private let service: String

  /// `service` is the Keychain item's, which tests change to keep out of the user's.
  public init(service: String = Self.defaultService) {
    self.service = service
  }

  public func key() throws -> String? {
    var query = item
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

  public func save(_ key: String) throws {
    let value = Data(key.utf8)
    switch SecItemUpdate(item as CFDictionary, [kSecValueData: value] as CFDictionary) {
    case errSecSuccess:
      return
    case errSecItemNotFound:
      var new = item
      new[kSecValueData] = value
      let status = SecItemAdd(new as CFDictionary, nil)
      guard status == errSecSuccess else { throw failure("save", status) }
    case let status:
      throw failure("save", status)
    }
  }

  public func remove() throws {
    let status = SecItemDelete(item as CFDictionary)
    guard status == errSecSuccess || status == errSecItemNotFound else {
      throw failure("remove", status)
    }
  }

  private var item: [CFString: Any] {
    [kSecClass: kSecClassGenericPassword, kSecAttrService: service, kSecAttrAccount: "default"]
  }

  private func failure(_ action: String, _ status: OSStatus) -> CrampetError {
    let reason = SecCopyErrorMessageString(status, nil) as String? ?? "status \(status)"
    return CrampetError(
      code: .storageFailed, message: "Can't \(action) the API key in the Keychain: \(reason)",
      hint: "Unlock the login Keychain, or set ANTHROPIC_API_KEY instead")
  }
}
