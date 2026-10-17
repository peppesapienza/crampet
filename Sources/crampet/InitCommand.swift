import ArgumentParser
import CrampetEngine
import CrampetProjects
import Foundation

/// `crampet init`: makes the app's folder a Crampet project.
struct InitCommand: AsyncParsableCommand {
  static let configuration = CommandConfiguration(
    commandName: "init",
    abstract: "Make the app's folder a Crampet project: write .crampet/crampet.yaml.",
    discussion: """
      Inspects the folder (as `crampet inspect` does), then writes .crampet/crampet.yaml with a \
      new project id, the app to test and the simulator to run it on (model and iOS version), \
      an empty .crampet/flows/ and a .crampet/.gitignore. Commit .crampet/: the id names the \
      project on every clone and CI runner. Refuses a folder that's already a project.
      """)

  @OptionGroup var folder: FolderArgument

  @Option(name: .long, help: "The scheme to test, when the folder has several apps.")
  var scheme: String?

  @Option(name: .long, help: "The bundle id to test, when a scheme builds several apps.")
  var bundleId: String?

  @Option(
    name: .long,
    help: "The simulator model to pin, as Xcode names it (default: the newest iPhone).")
  var device: String?

  func run() async throws {
    print("Inspecting \(folder.url.path(percentEncoded: false))…")
    let project = try await Engine().initProject(
      at: folder.url, scheme: scheme, bundleID: bundleId, device: device)
    let app = project.config.targets.ios.map { "\(AppTarget.ios($0))" } ?? "none"
    let pinned = project.config.device.ios.map { "\($0.model), iOS \($0.runtime ?? "newest")" }
    print(
      """
      Created .crampet/ in \(project.root.path(percentEncoded: false))
        crampet.yaml  project id \(project.id)
                      app: \(app)
                      device: \(pinned ?? "none")
        flows/        for the project's flow files
        .gitignore    keeps local files and environments' values out of git

      Commit .crampet/, then build the app with `crampet build`.
      """)
  }
}
