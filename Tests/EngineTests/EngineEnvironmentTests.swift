import CrampetEngine
import CrampetPrimitives
import Foundation
import Testing

/// Importing and listing an environment's values through Engine, as the CLI and app do.
struct EngineEnvironmentTests {
  static let password = "correct horse battery staple"

  @Test func importingWritesTheEnvironmentsFile() async throws {
    let project = try TestProjects.project()
    let source = project.appending(path: "ci.env")
    try Data("SECRET_PIN=1234\nTEST_USER_EMAIL=\"qa@example.com\"\n".utf8).write(to: source)
    let engine = try TestProjects.engine()
    let opened = try await engine.openProject(at: project)

    let imported = try await engine.importEnvironment(
      from: source, into: "staging", project: opened)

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
    let project = try TestProjects.project(
      staging: "SECRET_PIN=1111\nSECRET_TEST_USER_PASSWORD=from-file\nTEST_USER_EMAIL=qa\n")
    let engine = try TestProjects.engine(environment: [
      "SECRET_TEST_USER_PASSWORD": Self.password, "SECRET_API_TOKEN": "abc",
      "TEST_USER_EMAIL": "ci", "HOME": "/Users/qa",
    ])
    let opened = try await engine.openProject(at: project)

    let values = try await engine.values(of: "staging", project: opened)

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
      try await engine.values(of: nil, project: opened) == [
        ValueSummary(name: "API_TOKEN", kind: .secret, sources: [.environment]),
        ValueSummary(name: "TEST_USER_PASSWORD", kind: .secret, sources: [.environment]),
      ])
    var dumped = ""
    dump(engine, to: &dumped)
    #expect(!dumped.contains(Self.password))
    #expect(!"\(engine)".contains(Self.password))
  }

  @Test func anUndeclaredEnvironmentIsAnError() async throws {
    let project = try TestProjects.project()
    let source = project.appending(path: "ci.env")
    try Data("SECRET_PIN=1234\n".utf8).write(to: source)
    let engine = try TestProjects.engine()
    let opened = try await engine.openProject(at: project)

    let error = await #expect(throws: CrampetError.self) {
      try await engine.importEnvironment(from: source, into: "prod", project: opened)
    }

    #expect(error?.code == .invalidArguments)
    #expect(error?.message == "No environment `prod` in crampet.yaml")
  }

  @Test func aProjectWhoseFolderIsGoneIsAnError() async throws {
    let project = try TestProjects.project()
    let source = try TestProjects.folder().appending(path: "ci.env")
    try Data("SECRET_PIN=1234\n".utf8).write(to: source)
    let engine = try TestProjects.engine()
    let opened = try await engine.openProject(at: project)
    try FileManager.default.removeItem(at: project)

    let error = await #expect(throws: CrampetError.self) {
      try await engine.importEnvironment(from: source, into: "staging", project: opened)
    }

    #expect(error?.code == .invalidArguments)
    // Nothing is written where the project was.
    #expect(!FileManager.default.fileExists(atPath: project.path()))
  }

}
