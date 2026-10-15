import ArgumentParser
import CrampetEngine
import CrampetProjects
import Foundation

/// `crampet env`: an environment's variables and secrets, by name only (D39, D40).
struct EnvCommand: AsyncParsableCommand {
  static let configuration = CommandConfiguration(
    commandName: "env",
    abstract: "Import and list an environment's variables and secrets (names only, never values).",
    discussion: """
      crampet.yaml declares each environment's vars and secrets. A run with --env <name> reads \
      ${vars.NAME} from the env var NAME, then .crampet/env/<name>.env, and ${secrets.NAME} from \
      SECRET_NAME, then the same file. The file is gitignored.
      """,
    subcommands: [Import.self, List.self]
  )

  struct ProjectOption: ParsableArguments {
    @Option(
      name: .long,
      help: "A folder in the project; its nearest ancestor holding .crampet is the root.",
      completion: .directory)
    var project = "."

    /// Opens the project, for the calls that take it.
    func open(with engine: Engine) async throws -> Project {
      try await engine.openProject(
        at: URL(filePath: project, directoryHint: .isDirectory).absoluteURL)
    }
  }

  struct Import: AsyncParsableCommand {
    static let configuration = CommandConfiguration(
      abstract: "Add a dotenv file's entries to .crampet/env/<name>.env.",
      discussion: """
        Entries are named as a pipeline's env vars: NAME=value for a variable, SECRET_NAME=value \
        for a secret, each declared for the environment in crampet.yaml. Names already there are \
        replaced. Prints the names imported, never their values.
        """)

    @Argument(help: "A dotenv file: NAME=value lines.", completion: .file())
    var file: String

    @Option(name: .long, help: "The environment, as crampet.yaml declares it.")
    var env: String

    @OptionGroup var project: ProjectOption

    func run() async throws {
      let source = URL(filePath: file).absoluteURL
      let engine = Engine()
      let names = try await engine.importEnvironment(
        from: source, into: env, project: project.open(with: engine))
      print(
        "Imported \(names.count) value\(names.count == 1 ? "" : "s") into .crampet/env/\(env).env")
      for name in names { print("  \(name)") }
    }
  }

  struct List: AsyncParsableCommand {
    static let configuration = CommandConfiguration(
      abstract: "List what a run can use and where each value comes from, never the values.")

    @Option(name: .long, help: "The environment; without it, only SECRET_<NAME> env vars.")
    var env: String?

    @OptionGroup var project: ProjectOption

    func run() async throws {
      let engine = Engine()
      let values = try await engine.values(of: env, project: project.open(with: engine))
      guard !values.isEmpty else {
        print(
          env == nil
            ? "Nothing. Pass --env <name>, or set SECRET_<NAME>."
            : "Nothing: \(env ?? "") declares no vars or secrets in crampet.yaml.")
        return
      }
      let width = values.map(\.name.count).max() ?? 0
      for value in values {
        let kind = value.kind == .secret ? "secret  " : "variable"
        print(
          value.name.padding(toLength: width + 2, withPad: " ", startingAt: 0) + kind + "  "
            + value.origin(in: env))
      }
    }
  }
}

extension ValueSummary {
  /// Where a run gets the value, and what it overrides.
  fileprivate func origin(in environment: String?) -> String {
    let places = sources.map { $0.place(for: self, in: environment) }
    guard let first = places.first else { return "not set" }
    guard places.count > 1 else { return first }
    return "\(first) (overrides \(places.dropFirst().joined(separator: ", ")))"
  }
}

extension ValueSummary.Source {
  fileprivate func place(for value: ValueSummary, in environment: String?) -> String {
    switch self {
    case .environment: "$" + (value.kind == .secret ? "SECRET_" : "") + value.name
    case .file: ".crampet/env/\(environment ?? "").env"
    }
  }
}
