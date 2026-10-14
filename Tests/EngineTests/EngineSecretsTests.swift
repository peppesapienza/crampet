import CrampetEngine
import CrampetPrimitives
import Foundation
import Testing

/// Importing and listing a project's secrets through Engine, as the CLI and app do.
struct EngineSecretsTests {
  static let password = "correct horse battery staple"

  @Test func importingWritesTheProjectsSecretsFile() async throws {
    let project = try Self.project()
    let source = project.appending(path: "staging.env")
    try Data("CRAMPET_SECRET_PIN=1234\nTEST_USER_PASSWORD=\"\(Self.password)\"\n".utf8)
      .write(to: source)

    let imported = try await Engine(environment: [:]).importSecrets(from: source, project: project)

    #expect(imported == ["PIN", "TEST_USER_PASSWORD"])
    let file = project.appending(path: ".crampet/secrets.env")
    #expect(
      try String(contentsOf: file, encoding: .utf8)
        == "PIN=1234\nTEST_USER_PASSWORD=\"\(Self.password)\"\n")
    #expect(
      try String(contentsOf: project.appending(path: ".crampet/.gitignore"), encoding: .utf8)
        .contains("secrets.env"))
  }

  @Test func listingShowsNamesAndWhereTheyComeFrom() async throws {
    let project = try Self.project(secrets: "PIN=1111\nTEST_USER_PASSWORD=from-file\nEMPTY=\n")
    let engine = Engine(environment: [
      "CRAMPET_SECRET_TEST_USER_PASSWORD": Self.password, "CRAMPET_SECRET_API_TOKEN": "abc",
      "HOME": "/Users/qa",
    ])

    let secrets = try await engine.secrets(project: project)

    #expect(
      secrets == [
        SecretSummary(name: "API_TOKEN", sources: [.environment]),
        SecretSummary(name: "PIN", sources: [.file]),
        SecretSummary(name: "TEST_USER_PASSWORD", sources: [.environment, .file]),
      ])
    var dumped = ""
    dump(engine, to: &dumped)
    #expect(!dumped.contains(Self.password))
  }

  @Test func aFolderWithoutCrampetIsNotAProject() async throws {
    let folder = try Self.folder()
    let source = folder.appending(path: "staging.env")
    try Data("PIN=1234\n".utf8).write(to: source)
    let engine = Engine(environment: [:])

    let listing = await #expect(throws: CrampetError.self) {
      try await engine.secrets(project: folder)
    }
    let importing = await #expect(throws: CrampetError.self) {
      try await engine.importSecrets(from: source, project: folder)
    }

    #expect(listing?.code == .invalidArguments)
    #expect(importing?.code == .invalidArguments)
    // Nothing is created in a folder that isn't a project.
    #expect(!FileManager.default.fileExists(atPath: folder.appending(path: ".crampet").path()))
  }

  @Test func aFolderBelowTheRootIsInTheProject() async throws {
    let project = try Self.project(secrets: "PIN=1234\n")
    let sources = project.appending(path: "App/Sources")
    try FileManager.default.createDirectory(at: sources, withIntermediateDirectories: true)

    let secrets = try await Engine(environment: [:]).secrets(project: sources)

    #expect(secrets == [SecretSummary(name: "PIN", sources: [.file])])
  }

  @Test func aLinkedCrampetFolderIsAProject() async throws {
    let shared = try Self.project(secrets: "PIN=1234\n").appending(path: ".crampet")
    let project = try Self.folder()
    try FileManager.default.createSymbolicLink(
      at: project.appending(path: ".crampet"), withDestinationURL: shared)

    let secrets = try await Engine(environment: [:]).secrets(project: project)

    #expect(secrets == [SecretSummary(name: "PIN", sources: [.file])])
  }

  /// A new, empty folder.
  static func folder() throws -> URL {
    let folder = FileManager.default.temporaryDirectory
      .appending(path: "crampet-engine-\(UUID().uuidString)")
    try FileManager.default.createDirectory(at: folder, withIntermediateDirectories: true)
    return folder
  }

  /// A new project folder whose `.crampet` has `secrets.env` with `secrets`, if any.
  static func project(secrets: String? = nil) throws -> URL {
    let project = try folder()
    let directory = project.appending(path: ".crampet")
    try FileManager.default.createDirectory(at: directory, withIntermediateDirectories: true)
    if let secrets { try Data(secrets.utf8).write(to: directory.appending(path: "secrets.env")) }
    return project
  }
}
