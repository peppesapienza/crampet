import ArgumentParser

@main
struct CrampetCommand: AsyncParsableCommand {
  static let configuration = CommandConfiguration(
    commandName: "crampet",
    abstract:
      "Describe a user journey in plain English; get a deterministic, self-healing e2e test.",
    version: "0.0.1"
  )
}
