import CrampetEngine
import Foundation

/// Folders, projects and engines for Engine's tests, each new and in the temporary directory.
enum TestProjects {
  static let id = "3F2504E0-4F89-41D3-9A0C-0305E82C3301"

  /// A new, empty folder.
  static func folder() throws -> URL {
    let folder = FileManager.default.temporaryDirectory
      .appending(path: "crampet-engine-\(UUID().uuidString)", directoryHint: .isDirectory)
    try FileManager.default.createDirectory(at: folder, withIntermediateDirectories: true)
    return folder
  }

  /// An engine with a store of its own, so tests never touch the machine's.
  static func engine(environment: [String: String] = [:], store: URL? = nil) throws -> Engine {
    Engine(
      configuration: EngineConfiguration(
        store: try store ?? folder().appending(path: "store"), environment: environment))
  }

  /// A new project whose `crampet.yaml` declares `staging`, with `env/staging.env` holding
  /// `staging`, if any, and these flow files, by path under `.crampet/flows/`.
  static func project(staging: String? = nil, flows: [String: String] = [:]) throws -> URL {
    let project = try folder()
    let directory = project.appending(path: ".crampet")
    try FileManager.default.createDirectory(
      at: directory.appending(path: "env"), withIntermediateDirectories: true)
    try Data(
      """
      crampet: 0
      project:
        id: \(id)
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
    for (path, text) in flows {
      let file = directory.appending(path: "flows").appending(path: path)
      try FileManager.default.createDirectory(
        at: file.deletingLastPathComponent(), withIntermediateDirectories: true)
      try Data(text.utf8).write(to: file)
    }
    return project
  }
}
