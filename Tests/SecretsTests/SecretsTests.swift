import CrampetPrimitives
import CrampetProjects
import CrampetSecrets
import Foundation
import Testing

/// An environment's file, the env-var and file chains Engine uses for secrets and variables, and
/// that none of them shows a secret when printed.
struct SecretsTests {
  static let password = "correct horse battery staple"

  /// `staging` in crampet.yaml: its variables and secrets.
  static let staging = try! ProjectConfig.Environment(
    vars: ["TEST_USER_EMAIL", "API_HOST", "EMPTY"],
    secrets: ["TEST_USER_PASSWORD", "API_TOKEN", "PIN", "HASHED"])

  // MARK: Environment

  @Test func theEnvironmentHoldsSecretsUnderThePrefix() async throws {
    let provider = EnvSecretProvider(environment: [
      "SECRET_TEST_USER_PASSWORD": Self.password, "SECRET_EMPTY": "", "HOME": "/Users/qa",
    ])
    #expect(try await provider.secret("TEST_USER_PASSWORD") == Self.password)
    #expect(provider.names == ["TEST_USER_PASSWORD"])
    // A pipeline expands a secret it doesn't have to "": that's unset, not an empty password.
    let error = await #expect(throws: CrampetError.self) { try await provider.secret("EMPTY") }
    #expect(error?.code == .secretNotFound)
    #expect(error?.hint == "Set SECRET_EMPTY")
    await #expect(throws: CrampetError.self) { try await provider.secret("HOME") }
  }

  @Test func theEnvironmentKeepsOnlySecretNames() {
    let provider = EnvSecretProvider(environment: [
      "SECRET_": "1", "SECRET_1PIN": "2", "SECRET_A-B": "3", "SECRET__OK": "4",
    ])
    #expect(provider.names == ["_OK"])
  }

  // MARK: File

  @Test func theFileIsReadAsDotenv() async throws {
    let file = try Self.file(
      """
      # Shared staging account
      TEST_USER_EMAIL=qa@example.com # a comment
      SECRET_TEST_USER_PASSWORD=\(Self.password.replacing(" ", with: "-"))
      export SECRET_API_TOKEN = 'single $quoted # not a comment'
      SECRET_PIN="12\\"34\\n"\r
      SECRET_HASHED=abc#def
      EMPTY=
      SECRET_PIN=5678

      """)
    let secrets = ProjectSecrets(file: file, environment: [:])

    #expect(try file.variables() == ["TEST_USER_EMAIL": "qa@example.com"])
    #expect(try await secrets.secret("TEST_USER_PASSWORD") == "correct-horse-battery-staple")
    #expect(try await secrets.secret("API_TOKEN") == "single $quoted # not a comment")
    #expect(try await secrets.secret("PIN") == "5678")
    #expect(try await secrets.secret("HASHED") == "abc#def")
    let names = try file.names()
    #expect(names.variables == ["TEST_USER_EMAIL"])
    #expect(names.secrets == ["API_TOKEN", "HASHED", "PIN", "TEST_USER_PASSWORD"])
  }

  @Test func aMissingFileHasNoValues() async throws {
    let file = Self.file(in: Self.temporaryDirectory())
    #expect(try file.variables().isEmpty)
    let error = await #expect(throws: CrampetError.self) {
      try await ProjectSecrets(file: file, environment: [:]).secret("PIN")
    }
    #expect(error?.code == .secretNotFound)
    #expect(
      error?.hint
        == "Set SECRET_PIN, or add SECRET_PIN=… to \(file.url.path(percentEncoded: false))")
  }

  @Test(arguments: [
    ("SECRET_PIN 1234", "staging.env:2: expected NAME=value"),
    ("1PIN=1234", "staging.env:2: a name is letters, digits and _, and doesn't start with a digit"),
    (#"SECRET_PIN="1234"#, "staging.env:2: a quoted value has no closing \""),
    ("SECRET_PIN='12'34", "staging.env:2: unexpected text after a quoted value"),
    (
      "SECRET_CARD=1234",
      "staging.env:2: SECRET_CARD isn't one of `staging`'s secrets in crampet.yaml"
    ),
    ("PIN=1234", "staging.env:2: PIN isn't one of `staging`'s vars in crampet.yaml"),
  ])
  func aBadLineIsNamedByNumberNotText(line: String, message: String) async throws {
    let file = try Self.file("API_HOST=h\n\(line)\n")
    let error = #expect(throws: CrampetError.self) { try file.variables() }
    #expect(error?.code == .configInvalid)
    #expect(error?.message == ".crampet/env/\(message)")
    #expect(!"\(String(describing: error))".contains("1234"))
  }

  @Test func importingMergesIntoTheFileAndKeepsItOutOfGit() async throws {
    let directory = Self.temporaryDirectory()
    let file = Self.file(in: directory)
    try FileManager.default.createDirectory(
      at: file.url.deletingLastPathComponent(), withIntermediateDirectories: true)
    try Data("# Staging\nSECRET_PIN=1111\nAPI_HOST=h\nSECRET_PIN=2222\n".utf8).write(to: file.url)
    let source = directory.deletingLastPathComponent().appending(path: "ci.env")
    try Data(
      "SECRET_PIN=9999\nSECRET_TEST_USER_PASSWORD=\"\(Self.password)\"\nTEST_USER_EMAIL=qa\n".utf8
    ).write(to: source)

    let imported = try file.importValues(from: source)

    #expect(imported == ["SECRET_PIN", "SECRET_TEST_USER_PASSWORD", "TEST_USER_EMAIL"])
    // The first PIN line is replaced and the later one goes; comments and other names stay.
    #expect(
      try String(contentsOf: file.url, encoding: .utf8)
        == "# Staging\nSECRET_PIN=9999\nAPI_HOST=h\n"
        + "SECRET_TEST_USER_PASSWORD=\"\(Self.password)\"\nTEST_USER_EMAIL=qa\n")
    let attributes = try FileManager.default.attributesOfItem(
      atPath: file.url.path(percentEncoded: false))
    #expect((attributes[.posixPermissions] as? Int) == 0o600)

    let gitignore = directory.appending(path: ".gitignore")
    #expect(try String(contentsOf: gitignore, encoding: .utf8) == "local/\nenv/*.env\n")
    // Importing again doesn't list it twice; values that need quotes round-trip.
    try Data(#"SECRET_API_TOKEN=" a \"b\" # c\\ ""#.utf8).write(to: source)
    try file.importValues(from: source)
    #expect(
      try await ProjectSecrets(file: file, environment: [:]).secret("API_TOKEN") == #" a "b" # c\ "#
    )
    #expect(try String(contentsOf: gitignore, encoding: .utf8) == "local/\nenv/*.env\n")
  }

  @Test func importingAddsTheFilesToAnExistingGitignore() throws {
    let directory = Self.temporaryDirectory()
    let gitignore = directory.appending(path: ".gitignore")
    try Data("local/".utf8).write(to: gitignore)
    let source = directory.appending(path: "import.env")
    try Data("SECRET_PIN=1234\n".utf8).write(to: source)

    try Self.file(in: directory).importValues(from: source)

    #expect(try String(contentsOf: gitignore, encoding: .utf8) == "local/\nenv/*.env\n")
  }

  @Test func importingAMissingFileIsAnError() throws {
    let directory = Self.temporaryDirectory()
    let file = Self.file(in: directory)

    let error = #expect(throws: CrampetError.self) {
      try file.importValues(from: directory.appending(path: "missing.env"))
    }

    #expect(error?.code == .invalidArguments)
    #expect(!FileManager.default.fileExists(atPath: file.url.path(percentEncoded: false)))
  }

  @Test func importingAnUndeclaredNameImportsNothing() throws {
    let file = try Self.file("API_HOST=h\n")
    let source = file.url.deletingLastPathComponent().appending(path: "ci.env")
    try Data("SECRET_PIN=1\nGITHUB_TOKEN=abc\n".utf8).write(to: source)

    let error = #expect(throws: CrampetError.self) { try file.importValues(from: source) }

    #expect(error?.code == .configInvalid)
    #expect(
      error?.message == "ci.env:2: GITHUB_TOKEN isn't one of `staging`'s vars in crampet.yaml")
    #expect(try String(contentsOf: file.url, encoding: .utf8) == "API_HOST=h\n")
  }

  @Test func importingSkipsEmptyValues() async throws {
    let file = try Self.file("SECRET_PIN=1234\n")
    let source = file.url.deletingLastPathComponent().appending(path: "template.env")
    try Data("SECRET_PIN=\nSECRET_API_TOKEN=\nAPI_HOST=abc\n".utf8).write(to: source)

    #expect(try file.importValues(from: source) == ["API_HOST"])
    #expect(try file.names().secrets == ["PIN"])
  }

  // MARK: Chains

  @Test func theEnvironmentWinsOverTheFileForSecrets() async throws {
    let file = try Self.file("SECRET_PIN=1111\nSECRET_TEST_USER_PASSWORD=from-file\n")
    let secrets = ProjectSecrets(
      file: file,
      environment: ["SECRET_TEST_USER_PASSWORD": Self.password, "SECRET_GITHUB": "ghp"])

    #expect(try await secrets.secret("TEST_USER_PASSWORD") == Self.password)
    #expect(try await secrets.secret("PIN") == "1111")
    // The prefix is the allow-list: any `SECRET_<NAME>` is a secret, declared or not.
    #expect(try await secrets.secret("GITHUB") == "ghp")
    #expect(
      try secrets.sources() == [
        "API_TOKEN": [], "HASHED": [], "PIN": [.file], "GITHUB": [.environment],
        "TEST_USER_PASSWORD": [.environment, .file],
      ])
    // Each one's value from its first source; a declared secret nothing sets has none.
    #expect(
      try secrets.values() == [
        "PIN": "1111", "GITHUB": "ghp", "TEST_USER_PASSWORD": Self.password,
      ])
  }

  @Test func withoutAnEnvironmentSecretsComeFromEnvVarsOnly() async throws {
    let secrets = ProjectSecrets(file: nil, environment: ["SECRET_PIN": "1234"])

    #expect(try await secrets.secret("PIN") == "1234")
    let error = await #expect(throws: CrampetError.self) { try await secrets.secret("NOPE") }
    #expect(error?.hint == "Set SECRET_NOPE, or select an environment whose file has it with --env")
  }

  @Test func variablesAreReadOnlyWhenDeclaredAndTheEnvironmentWins() throws {
    let file = try Self.file("TEST_USER_EMAIL=file@example.com\nAPI_HOST=staging.example.com\n")
    let variables = ProjectVariables(
      file: file,
      environment: [
        "TEST_USER_EMAIL": "ci@example.com", "EMPTY": "", "GITHUB_TOKEN": "ghp", "HOME": "/",
      ])

    #expect(
      try variables.values() == [
        "TEST_USER_EMAIL": "ci@example.com", "API_HOST": "staging.example.com",
      ])
    #expect(
      try variables.sources() == [
        "TEST_USER_EMAIL": [.environment, .file], "API_HOST": [.file], "EMPTY": [],
      ])
  }

  // MARK: Printing

  @Test func printingAProviderNeverShowsAValue() throws {
    let file = try Self.file("SECRET_PIN=\(Self.password)\n")
    let secrets = ProjectSecrets(
      file: file, environment: ["SECRET_TEST_USER_PASSWORD": Self.password])
    var dumped = ""
    dump(secrets, to: &dumped)
    dump(secrets.environment, to: &dumped)
    dump(file, to: &dumped)
    let printed = [
      String(describing: secrets), String(reflecting: secrets), "\(secrets.environment)",
      String(reflecting: secrets.environment), "\(file)", dumped,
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

  /// `staging`'s file in `directory`.
  static func file(in directory: URL) -> EnvironmentFile {
    EnvironmentFile(directory: directory, environment: "staging", declaration: staging)
  }

  /// `staging`'s `env/staging.env` with `text`, in a new folder.
  static func file(_ text: String) throws -> EnvironmentFile {
    let file = file(in: temporaryDirectory())
    try FileManager.default.createDirectory(
      at: file.url.deletingLastPathComponent(), withIntermediateDirectories: true)
    try Data(text.utf8).write(to: file.url)
    return file
  }
}
