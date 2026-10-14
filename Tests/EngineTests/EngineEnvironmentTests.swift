import CrampetEngine
import CrampetPrimitives
import Foundation
import Testing

/// Importing and listing an environment's values through Engine, as the CLI and app do.
struct EngineEnvironmentTests {
  static let password = "correct horse battery staple"

  @Test func importingWritesTheEnvironmentsFile() async throws {
    let project = try Self.project()
    let source = project.appending(path: "ci.env")
    try Data("SECRET_PIN=1234\nTEST_USER_EMAIL=\"qa@example.com\"\n".utf8).write(to: source)

    let imported = try await Engine(environment: [:])
      .importEnvironment(from: source, into: "staging", project: project)

    #expect(imported == ["SECRET_PIN", "TEST_USER_EMAIL"])
    let file = project.appending(path: ".crampet/env/staging.env")
    #expect(
      try String(contentsOf: file, encoding: .utf8)
        == "SECRET_PIN=1234\nTEST_USER_EMAIL=qa@example.com\n")
    #expect(
      try String(contentsOf: project.appending(path: ".crampet/.gitignore"), encoding: .utf8)
        .contains("env/*.env"))
  }

  @Test func listingShowsNamesAndWhereTheyComeFrom() async throws {
    let project = try Self.project(
      staging: "SECRET_PIN=1111\nSECRET_TEST_USER_PASSWORD=from-file\nTEST_USER_EMAIL=qa\n")
    let engine = Engine(environment: [
      "SECRET_TEST_USER_PASSWORD": Self.password, "SECRET_API_TOKEN": "abc",
      "TEST_USER_EMAIL": "ci", "HOME": "/Users/qa",
    ])

    let values = try await engine.values(of: "staging", project: project)

    #expect(
      values == [
        ValueSummary(name: "API_HOST", kind: .variable, sources: []),
        ValueSummary(name: "API_TOKEN", kind: .secret, sources: [.environment]),
        ValueSummary(name: "PIN", kind: .secret, sources: [.file]),
        ValueSummary(name: "TEST_USER_EMAIL", kind: .variable, sources: [.environment, .file]),
        ValueSummary(name: "TEST_USER_PASSWORD", kind: .secret, sources: [.environment, .file]),
      ])
    // Without an environment, only `SECRET_<NAME>` env vars.
    #expect(
      try await engine.values(of: nil, project: project) == [
        ValueSummary(name: "API_TOKEN", kind: .secret, sources: [.environment]),
        ValueSummary(name: "TEST_USER_PASSWORD", kind: .secret, sources: [.environment]),
      ])
    var dumped = ""
    dump(engine, to: &dumped)
    #expect(!dumped.contains(Self.password))
    #expect(!"\(engine)".contains(Self.password))
  }

  @Test func anUndeclaredEnvironmentIsAnError() async throws {
    let project = try Self.project()
    let source = project.appending(path: "ci.env")
    try Data("SECRET_PIN=1234\n".utf8).write(to: source)
    let engine = Engine(environment: [:])

    let error = await #expect(throws: CrampetError.self) {
      try await engine.importEnvironment(from: source, into: "prod", project: project)
    }

    #expect(error?.code == .invalidArguments)
    #expect(error?.message == "No environment `prod` in crampet.yaml")
  }

  @Test func aFolderWithoutCrampetIsNotAProject() async throws {
    let folder = try Self.folder()
    let source = folder.appending(path: "staging.env")
    try Data("SECRET_PIN=1234\n".utf8).write(to: source)
    let engine = Engine(environment: [:])

    let listing = await #expect(throws: CrampetError.self) {
      try await engine.values(of: nil, project: folder)
    }
    let importing = await #expect(throws: CrampetError.self) {
      try await engine.importEnvironment(from: source, into: "staging", project: folder)
    }

    #expect(listing?.code == .invalidArguments)
    #expect(importing?.code == .invalidArguments)
    // Nothing is created in a folder that isn't a project.
    #expect(!FileManager.default.fileExists(atPath: folder.appending(path: ".crampet").path()))
  }

  @Test func aFolderBelowTheRootIsInTheProject() async throws {
    let project = try Self.project(staging: "SECRET_PIN=1234\n")
    let sources = project.appending(path: "App/Sources")
    try FileManager.default.createDirectory(at: sources, withIntermediateDirectories: true)

    let values = try await Engine(environment: [:]).values(of: "staging", project: sources)

    #expect(values.first { $0.name == "PIN" }?.sources == [.file])
  }

  @Test func aLinkedCrampetFolderIsAProject() async throws {
    let shared = try Self.project(staging: "SECRET_PIN=1234\n").appending(path: ".crampet")
    let project = try Self.folder()
    try FileManager.default.createSymbolicLink(
      at: project.appending(path: ".crampet"), withDestinationURL: shared)

    let values = try await Engine(environment: [:]).values(of: "staging", project: project)

    #expect(values.first { $0.name == "PIN" }?.sources == [.file])
  }

  /// A new, empty folder.
  static func folder() throws -> URL {
    let folder = FileManager.default.temporaryDirectory
      .appending(path: "crampet-engine-\(UUID().uuidString)")
    try FileManager.default.createDirectory(at: folder, withIntermediateDirectories: true)
    return folder
  }

  /// A new project whose `crampet.yaml` declares `staging`, with `env/staging.env` holding
  /// `staging`, if any.
  static func project(staging: String? = nil) throws -> URL {
    let project = try folder()
    let directory = project.appending(path: ".crampet")
    try FileManager.default.createDirectory(
      at: directory.appending(path: "env"), withIntermediateDirectories: true)
    try Data(
      """
      crampet: 0
      project:
        id: 3F2504E0-4F89-41D3-9A0C-0305E82C3301
      targets:
        ios: { project: App.xcodeproj, scheme: App, bundleId: com.example.app }
      environments:
        staging:
          vars: [TEST_USER_EMAIL, API_HOST]
          secrets: [TEST_USER_PASSWORD, PIN]

      """.utf8
    ).write(to: directory.appending(path: "crampet.yaml"))
    if let staging {
      try Data(staging.utf8).write(to: directory.appending(path: "env/staging.env"))
    }
    return project
  }
}
