import CrampetPrimitives
import CrampetProjects
import CrampetSecrets
import Foundation
import Testing

/// The environment and file secret providers, the chain Engine uses, and that none of them
/// shows a value when printed.
struct SecretsTests {
  static let password = "correct horse battery staple"

  // MARK: Environment

  @Test func theEnvironmentHoldsSecretsUnderThePrefix() async throws {
    let provider = EnvSecretProvider(environment: [
      "CRAMPET_SECRET_TEST_USER_PASSWORD": Self.password, "CRAMPET_SECRET_EMPTY": "",
      "HOME": "/Users/qa",
    ])
    #expect(try await provider.secret("TEST_USER_PASSWORD") == Self.password)
    #expect(provider.names == ["TEST_USER_PASSWORD"])
    // CI expands a secret it doesn't have to "": that's unset, not an empty password.
    let error = await #expect(throws: CrampetError.self) { try await provider.secret("EMPTY") }
    #expect(error?.code == .secretNotFound)
    #expect(error?.hint == "Set CRAMPET_SECRET_EMPTY")
    await #expect(throws: CrampetError.self) { try await provider.secret("HOME") }
  }

  @Test func theEnvironmentKeepsOnlySecretNames() {
    let provider = EnvSecretProvider(environment: [
      "CRAMPET_SECRET_": "1", "CRAMPET_SECRET_1PIN": "2", "CRAMPET_SECRET_A-B": "3",
      "CRAMPET_SECRET__OK": "4",
    ])
    #expect(provider.names == ["_OK"])
  }

  // MARK: File

  @Test func theFileIsReadAsDotenv() async throws {
    let file = try Self.file(
      """
      # Shared staging account
      TEST_USER_PASSWORD=\(Self.password.replacing(" ", with: "-")) # a comment
      export API_TOKEN = 'single $quoted # not a comment'
      PIN="12\\"34\\n"\r
      HASHED=abc#def
      EMPTY=
      PIN=5678

      """)
    #expect(try await file.secret("TEST_USER_PASSWORD") == "correct-horse-battery-staple")
    #expect(try await file.secret("API_TOKEN") == "single $quoted # not a comment")
    #expect(try await file.secret("PIN") == "5678")
    #expect(try await file.secret("HASHED") == "abc#def")
    await #expect(throws: CrampetError.self) { try await file.secret("EMPTY") }
    #expect(try file.names() == ["API_TOKEN", "HASHED", "PIN", "TEST_USER_PASSWORD"])

    let quoted = try Self.file(#"PIN="12\"34\n""#)
    #expect(try await quoted.secret("PIN") == "12\"34\n")
  }

  @Test func aMissingFileHasNoSecrets() async throws {
    let file = SecretsFile(directory: Self.temporaryDirectory())
    #expect(try file.names().isEmpty)
    let error = await #expect(throws: CrampetError.self) { try await file.secret("PIN") }
    #expect(error?.code == .secretNotFound)
  }

  @Test(arguments: [
    ("PIN 1234", "secrets.env:2: expected NAME=value"),
    ("1PIN=1234", "secrets.env:2: a name is letters, digits and _, and doesn't start with a digit"),
    (#"PIN="1234"#, "secrets.env:2: a quoted value has no closing \""),
    ("PIN='12'34", "secrets.env:2: unexpected text after a quoted value"),
  ])
  func aBadLineIsNamedByNumberNotText(line: String, message: String) async throws {
    let file = try Self.file("OK=1\n\(line)\n")
    let error = await #expect(throws: CrampetError.self) { try await file.secret("OK") }
    #expect(error?.code == .configInvalid)
    #expect(error?.message == ".crampet/\(message)")
    #expect(!"\(String(describing: error))".contains("1234"))
  }

  @Test func importingMergesIntoTheFileAndKeepsItOutOfGit() async throws {
    let directory = Self.temporaryDirectory()
    let file = SecretsFile(directory: directory)
    try Data("# Staging\nPIN=1111\nKEEP=1\nPIN=2222\n".utf8).write(to: file.url)
    let source = directory.deletingLastPathComponent().appending(path: "ci.env")
    try Data("CRAMPET_SECRET_PIN=9999\nTEST_USER_PASSWORD=\"\(Self.password)\"\n".utf8)
      .write(to: source)

    let imported = try file.importSecrets(from: source)

    #expect(imported == ["PIN", "TEST_USER_PASSWORD"])
    // The first PIN line is replaced and the later one goes; comments and other names stay.
    #expect(
      try String(contentsOf: file.url, encoding: .utf8)
        == "# Staging\nPIN=9999\nKEEP=1\nTEST_USER_PASSWORD=\"\(Self.password)\"\n")
    #expect(try await file.secret("TEST_USER_PASSWORD") == Self.password)
    let attributes = try FileManager.default.attributesOfItem(
      atPath: file.url.path(percentEncoded: false))
    #expect((attributes[.posixPermissions] as? Int) == 0o600)

    let gitignore = directory.appending(path: ".gitignore")
    #expect(try String(contentsOf: gitignore, encoding: .utf8) == "local/\nsecrets.env\n")
    // Importing again doesn't list it twice; values that need quotes round-trip.
    try Data(#"WEIRD=" a \"b\" # c\\ ""#.utf8).write(to: source)
    try file.importSecrets(from: source)
    #expect(try await file.secret("WEIRD") == #" a "b" # c\ "#)
    #expect(try String(contentsOf: gitignore, encoding: .utf8) == "local/\nsecrets.env\n")
  }

  @Test func importingAddsTheFileToAnExistingGitignore() throws {
    let directory = Self.temporaryDirectory()
    let gitignore = directory.appending(path: ".gitignore")
    try Data("local/".utf8).write(to: gitignore)
    let source = directory.appending(path: "import.env")
    try Data("PIN=1234\n".utf8).write(to: source)

    try SecretsFile(directory: directory).importSecrets(from: source)

    #expect(try String(contentsOf: gitignore, encoding: .utf8) == "local/\nsecrets.env\n")
  }

  @Test func importingAMissingFileIsAnError() throws {
    let directory = Self.temporaryDirectory()
    let source = directory.appending(path: "missing.env")
    let file = SecretsFile(directory: directory)

    let error = #expect(throws: CrampetError.self) { try file.importSecrets(from: source) }

    #expect(error?.code == .invalidArguments)
    #expect(!FileManager.default.fileExists(atPath: file.url.path(percentEncoded: false)))
  }

  @Test(arguments: [
    ("CRAMPET_SECRET_=1234", "CRAMPET_SECRET_ names no secret after CRAMPET_SECRET_"),
    ("CRAMPET_SECRET_1PIN=1234", "CRAMPET_SECRET_1PIN names no secret after CRAMPET_SECRET_"),
    ("CRAMPET_SECRET_OK=1234", "OK is set both as OK and as CRAMPET_SECRET_OK"),
  ])
  func importingABadNameImportsNothing(line: String, message: String) throws {
    let file = try Self.file("KEEP=1\n")
    let source = file.url.deletingLastPathComponent().appending(path: "ci.env")
    try Data("OK=1\n\(line)\n".utf8).write(to: source)

    let error = #expect(throws: CrampetError.self) { try file.importSecrets(from: source) }

    #expect(error?.code == .configInvalid)
    #expect(error?.message == "ci.env:2: \(message)")
    #expect(try String(contentsOf: file.url, encoding: .utf8) == "KEEP=1\n")
  }

  @Test func importingSkipsEmptyValues() async throws {
    let file = try Self.file("PIN=1234\n")
    let source = file.url.deletingLastPathComponent().appending(path: "template.env")
    try Data("PIN=\nTOKEN=\nNEW=abc\n".utf8).write(to: source)

    #expect(try file.importSecrets(from: source) == ["NEW"])
    #expect(try await file.secret("PIN") == "1234")
    #expect(try file.names() == ["NEW", "PIN"])
  }

  // MARK: Chain

  @Test func theEnvironmentWinsOverTheFile() async throws {
    let directory = Self.temporaryDirectory()
    try Data("PIN=1111\nTEST_USER_PASSWORD=from-file\n".utf8).write(
      to: directory.appending(path: "secrets.env"))
    let secrets = ProjectSecrets(
      directory: directory, environment: ["CRAMPET_SECRET_TEST_USER_PASSWORD": Self.password])

    #expect(try await secrets.secret("TEST_USER_PASSWORD") == Self.password)
    #expect(try await secrets.secret("PIN") == "1111")
    let error = await #expect(throws: CrampetError.self) { try await secrets.secret("NOPE") }
    #expect(error?.code == .secretNotFound)
    #expect(
      error?.hint
        == "Set CRAMPET_SECRET_NOPE, or add NOPE=… to "
        + directory.appending(path: "secrets.env").path(percentEncoded: false))
  }

  // MARK: Printing

  @Test func printingAProviderNeverShowsAValue() throws {
    let directory = Self.temporaryDirectory()
    let secrets = ProjectSecrets(
      directory: directory, environment: ["CRAMPET_SECRET_TEST_USER_PASSWORD": Self.password])
    var dumped = ""
    dump(secrets, to: &dumped)
    dump(secrets.environment, to: &dumped)
    let printed = [
      String(describing: secrets), String(reflecting: secrets), "\(secrets.environment)",
      String(reflecting: secrets.environment), "\(secrets.file)", dumped,
    ]
    #expect(printed.allSatisfy { !$0.contains(Self.password) })
    #expect("\(secrets.environment)" == #"EnvSecretProvider(names: ["TEST_USER_PASSWORD"])"#)
  }

  // MARK: Helpers

  /// A new, empty folder standing in for a project's `.crampet`.
  static func temporaryDirectory() -> URL {
    let directory = FileManager.default.temporaryDirectory
      .appending(path: "crampet-secrets-\(UUID().uuidString)").appending(path: ".crampet")
    try? FileManager.default.createDirectory(at: directory, withIntermediateDirectories: true)
    return directory
  }

  /// A `secrets.env` with `text`, in a new folder.
  static func file(_ text: String) throws -> SecretsFile {
    let file = SecretsFile(directory: temporaryDirectory())
    try Data(text.utf8).write(to: file.url)
    return file
  }
}
