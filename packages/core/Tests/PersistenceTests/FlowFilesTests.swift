import CrampetFlows
import CrampetPrimitives
import Foundation
import Testing

@testable import CrampetPersistence

struct FlowFilesTests {
  static let fixtureFlows = URL(filePath: #filePath)
    .deletingLastPathComponent().deletingLastPathComponent().deletingLastPathComponent()
    .deletingLastPathComponent().deletingLastPathComponent()
    .appending(path: "fixtures/sample-ios-app/.crampet/flows", directoryHint: .isDirectory)

  @Test func loadsTheFixtureFlows() async throws {
    let library = try await FlowFiles(directory: Self.fixtureFlows).library()

    #expect(
      library.flows.map(\.id) == [
        "auth.otp", "auth.sign-in", "auth.sign-in-open-settings", "home.details-sheet",
        "pay.delete-card", "pay.single-use-card",
      ])
    #expect(
      library.path(of: "auth.sign-in-open-settings") == "auth/sign-in-open-settings.flow.yaml")
  }

  /// Hand-written flows are kept canonical, so saving one (a heal, say) changes only what changed.
  @Test func fixtureFlowsAreCanonical() async throws {
    let library = try await FlowFiles(directory: Self.fixtureFlows).library()

    for flow in library.flows {
      let path = try #require(library.path(of: flow.id))
      let text = try String(
        contentsOf: Self.fixtureFlows.appending(path: path), encoding: .utf8)
      #expect(flow.yaml == text, "\(path) isn't canonical")
    }
  }

  @Test func hasNoFlowsWithoutAFolder() async throws {
    try await withTemporaryFolder { folder in
      let files = FlowFiles(directory: folder.appending(path: "flows"))
      let library = try await files.library()
      #expect(library.flows.isEmpty)
    }
  }

  @Test func readsOnlyFlowFilesInAnyFolder() async throws {
    try await withTemporaryFolder { folder in
      try write(Self.flow("auth.login"), to: folder.appending(path: "a/b/login.flow.yaml"))
      try write("not a flow", to: folder.appending(path: "a/notes.yaml"))

      let library = try await FlowFiles(directory: folder).library()

      #expect(library.flows.map(\.id) == ["auth.login"])
      #expect(library.path(of: "auth.login") == "a/b/login.flow.yaml")
    }
  }

  @Test func reportsAFileThatDoesntRead() async throws {
    try await withTemporaryFolder { folder in
      try write("crampet: 0\nid: auth.login\nnope: 1\n", to: folder.appending(path: "x.flow.yaml"))

      await #expect {
        try await FlowFiles(directory: folder).library()
      } throws: { error in
        (error as? CrampetError)?.message.hasPrefix("x.flow.yaml:3:1:") == true
      }
    }
  }

  @Test func savesCanonicallyWhereTheFlowBelongs() async throws {
    try await withTemporaryFolder { folder in
      let files = FlowFiles(directory: folder.appending(path: "flows"))
      let login = try Flow(yaml: Self.flow("auth.login"))
      try await files.save(login)

      let path = folder.appending(path: "flows/auth/login.flow.yaml")
      let text = try String(contentsOf: path, encoding: .utf8)
      let saved = try await files.library().flow("auth.login")
      #expect(text == login.yaml)
      #expect(saved == login)

      // An existing flow stays in its own file.
      let moved = folder.appending(path: "flows/elsewhere.flow.yaml")
      try FileManager.default.moveItem(at: path, to: moved)
      let tagged = try Flow(yaml: Self.flow("auth.login", tags: "[smoke]"))
      try await files.save(tagged)

      let movedText = try String(contentsOf: moved, encoding: .utf8)
      #expect(movedText == tagged.yaml)
      #expect(!FileManager.default.fileExists(atPath: path.path(percentEncoded: false)))
    }
  }

  private static func flow(_ id: String, tags: String = "[]") -> String {
    """
    crampet: 0
    id: \(id)
    name: Name
    intent: Intent
    tags: \(tags)
    steps:
      - id: s1
        intent: Hide it
        hideKeyboard: {}
    """
  }
}

private func write(_ text: String, to file: URL) throws {
  try FileManager.default.createDirectory(
    at: file.deletingLastPathComponent(), withIntermediateDirectories: true)
  try Data(text.utf8).write(to: file)
}
