import ArgumentParser
import CrampetEngine
import Foundation

/// `crampet secrets`: a project's secrets, by name only (D39).
struct SecretsCommand: AsyncParsableCommand {
  static let configuration = CommandConfiguration(
    commandName: "secrets",
    abstract: "Import and list the project's secrets (names only, never values).",
    discussion: """
      A run looks for ${secrets.NAME} in CRAMPET_SECRET_<NAME> first, then in the project's \
      gitignored .crampet/secrets.env.
      """,
    subcommands: [Import.self, List.self]
  )

  struct Project: ParsableArguments {
    @Option(
      name: .long,
      help: "A folder in the project; its nearest ancestor holding .crampet is the root.",
      completion: .directory)
    var project = "."

    var url: URL { URL(filePath: project, directoryHint: .isDirectory).absoluteURL }
  }

  struct Import: AsyncParsableCommand {
    static let configuration = CommandConfiguration(
      abstract: "Add a dotenv file's secrets to .crampet/secrets.env.",
      discussion: """
        Names already there are replaced. A CRAMPET_SECRET_ prefix is dropped, so a CI env file \
        imports as it is. Prints the names imported, never their values.
        """)

    @Argument(help: "A dotenv file: NAME=value lines.", completion: .file())
    var file: String

    @OptionGroup var project: Project

    func run() async throws {
      let source = URL(filePath: file).absoluteURL
      let names = try await Engine().importSecrets(from: source, project: project.url)
      print(
        "Imported \(names.count) secret\(names.count == 1 ? "" : "s") into .crampet/secrets.env")
      for name in names { print("  \(name)") }
    }
  }

  struct List: AsyncParsableCommand {
    static let configuration = CommandConfiguration(
      abstract: "List the secrets a run can use and where each comes from, never their values.")

    @OptionGroup var project: Project

    func run() async throws {
      let secrets = try await Engine().secrets(project: project.url)
      guard !secrets.isEmpty else {
        print(
          "No secrets. Import a dotenv file with `crampet secrets import <file>`, or set "
            + "CRAMPET_SECRET_<NAME>.")
        return
      }
      let width = secrets.map(\.name.count).max() ?? 0
      for secret in secrets {
        print(secret.name.padding(toLength: width + 2, withPad: " ", startingAt: 0) + secret.origin)
      }
    }
  }
}

extension SecretSummary {
  /// Where a run gets the value, and what it overrides.
  fileprivate var origin: String {
    let places = sources.map(\.place)
    guard places.count > 1 else { return places.joined() }
    return "\(places[0]) (overrides \(places.dropFirst().joined(separator: ", ")))"
  }
}

extension SecretSummary.Source {
  fileprivate var place: String {
    switch self {
    case .environment: "environment"
    case .file: ".crampet/secrets.env"
    }
  }
}
