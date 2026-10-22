import Foundation
import Testing

@testable import CrampetAgents

/// The real Keychain, under a service of its own that each test removes. Off on CI, whose runners
/// may have no unlocked login Keychain (a write then fails or waits for a prompt).
@Suite(.enabled(if: ProcessInfo.processInfo.environment["CI"] == nil, "Needs the login Keychain"))
struct KeychainAPIKeyStoreTests {
  let store = KeychainAPIKeyStore(service: "dev.crampet.tests.\(UUID().uuidString)")

  @Test func aKeyIsSavedReplacedAndRemoved() throws {
    defer { try? store.remove() }
    #expect(try store.key() == nil)
    try store.save("sk-ant-first")
    #expect(try store.key() == "sk-ant-first")
    try store.save("sk-ant-second")
    #expect(try store.key() == "sk-ant-second")
    try store.remove()
    #expect(try store.key() == nil)
  }

  @Test func removingNothingIsFine() throws {
    try store.remove()
  }
}
