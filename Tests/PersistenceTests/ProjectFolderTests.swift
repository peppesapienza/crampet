import CrampetPrimitives
import CrampetProjects
import Foundation
import Testing

@testable import CrampetPersistence

/// A project's checkout on disk: creating its `.crampet` folder and finding it again.
struct ProjectFolderTests {
  static let config = try! ProjectConfig(
    id: "0D4C2B8E-6A1F-4E3D-9B7C-5A2E1F0D3C4B",
    targets: ProjectConfig.Targets(
      ios: ProjectConfig.IOSTarget(
        container: .project("App.xcodeproj"), scheme: "App", bundleID: "com.example.app")))

  @Test func createsTheConfigAndFlowsAndFindsThemAgain() async throws {
    try await withTemporaryFolder { root in
      let folder = ProjectFolder(root: root)

      try folder.create(Self.config)

      #expect(try folder.config() == Self.config)
      #expect(try await folder.flows.library().flows.isEmpty)
      let below = root.appending(path: "App/Sources")
      try FileManager.default.createDirectory(at: below, withIntermediateDirectories: true)
      #expect(try ProjectFolder(containing: below) == folder)
    }
  }

  @Test func refusesAProjectThatIsAlreadyThere() async throws {
    try await withTemporaryFolder { root in
      let folder = ProjectFolder(root: root)
      try folder.create(Self.config)

      let error = #expect(throws: CrampetError.self) { try folder.create(Self.config) }

      #expect(error?.code == .invalidArguments)
      #expect(error?.message.hasSuffix("is already a Crampet project") == true)
    }
  }

  @Test func refusesAFolderThatIsntOne() async throws {
    try await withTemporaryFolder { root in
      let file = root.appending(path: "file")
      try Data().write(to: file)

      let error = #expect(throws: CrampetError.self) {
        try ProjectFolder(root: file).create(Self.config)
      }

      #expect(error?.code == .invalidArguments)
    }
  }

  @Test func namesTheFileThatCouldntBeWritten() async throws {
    try await withTemporaryFolder { root in
      let crampet = root.appending(path: ".crampet")
      try FileManager.default.createDirectory(at: crampet, withIntermediateDirectories: true)
      try FileManager.default.setAttributes(
        [.posixPermissions: 0o500], ofItemAtPath: crampet.path())
      defer {
        try? FileManager.default.setAttributes(
          [.posixPermissions: 0o700], ofItemAtPath: crampet.path())
      }

      let error = #expect(throws: CrampetError.self) {
        try ProjectFolder(root: root).create(Self.config)
      }

      #expect(error?.code == .internal)
      #expect(error?.message.contains(".crampet/flows") == true)
    }
  }

  @Test func resolvesLinksInTheRoot() async throws {
    try await withTemporaryFolder { folder in
      let root = folder.appending(path: "app")
      try FileManager.default.createDirectory(at: root, withIntermediateDirectories: true)
      let link = folder.appending(path: "link")
      try FileManager.default.createSymbolicLink(at: link, withDestinationURL: root)

      #expect(ProjectFolder(root: link) == ProjectFolder(root: root))
    }
  }
}
