import ArgumentParser
import CrampetEngine

/// `crampet doctor`: whether this Mac has what Crampet needs, and what to do about what's missing.
struct DoctorCommand: AsyncParsableCommand {
  static let configuration = CommandConfiguration(
    commandName: "doctor",
    abstract: "Check Xcode, simulators, the driver build, Claude Code and the agents' sign-in.",
    discussion: """
      Builds CrampetDriver from sources if this Xcode hasn't built it yet, or checks that the \
      selected Xcode built an installed one, and sends Claude one minimal request. Exits 2 when \
      something every run needs fails; warnings (!) don't change it. Claude Code and the sign-in \
      only matter to `crampet author` and healing, so their failures don't change it either.
      """)

  @Flag(help: "Delete the simulators runs created when a model and OS had none, then check.")
  var clean = false

  func run() async throws {
    if clean {
      let deleted = try await Engine().deleteCreatedSimulators()
      print(
        deleted.isEmpty
          ? "No simulators Crampet created.\n"
          : "Deleted \(deleted.map(\.name).joined(separator: ", ")).\n")
    }
    print("Checking this Mac; the first run from sources builds CrampetDriver…\n")
    let report = await Engine().doctor().report()
    let width = DoctorReport.Check.Item.allCases.map(\.title.count).max() ?? 0
    let indent = String(repeating: " ", count: width + 4)
    for check in report.checks {
      let title = check.item.title.padding(toLength: width, withPad: " ", startingAt: 0)
      print("\(check.status.symbol) \(title)  \(check.summary)")
      if check.status == .failed, check.item.requirement == .agents {
        print(indent + "needed only by `crampet author` and healing")
      }
      if let hint = check.hint { print(indent + "hint: \(hint)") }
    }
    print()
    let verdict =
      switch report.verdict {
      case .ready: "Ready: runs and agents."
      case .readyForRuns: "Ready for runs; agents (author, healing) need the fixes above."
      case .notReady: "Not ready: fix the checks above."
      }
    print(report.hasWarnings ? verdict + " Check the warnings (!) above." : verdict)
    if report.verdict == .notReady { throw ExitCode(2) }
  }
}

extension DoctorReport.Check.Status {
  fileprivate var symbol: String {
    switch self {
    case .passed: "✓"
    case .warned: "!"
    case .failed: "✗"
    case .skipped: "-"
    }
  }
}
