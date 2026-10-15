import ArgumentParser
import CrampetEngine

/// `crampet doctor`: whether this Mac has what Crampet needs, and what to do about what's missing.
struct DoctorCommand: AsyncParsableCommand {
  static let configuration = CommandConfiguration(
    commandName: "doctor",
    abstract: "Check Xcode, simulators, the driver build, Claude Code and the agents' sign-in.",
    discussion: """
      Builds CrampetDriver if this Xcode hasn't built it yet, and sends Claude one minimal \
      request. Exits 2 when something every run needs fails. Claude Code and the sign-in only \
      matter to `crampet author` and healing, so their failures don't change the exit code.
      """)

  func run() async throws {
    print("Checking this Mac; the first run builds CrampetDriver…\n")
    let report = await Engine().doctor()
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
      if report.allPassed {
        "Ready: runs and agents."
      } else if report.canRun {
        "Ready for runs; agents (author, healing) need the fixes above."
      } else {
        "Not ready: fix the checks above."
      }
    print(verdict)
    if !report.canRun { throw ExitCode(2) }
  }
}

extension DoctorReport.Check.Status {
  fileprivate var symbol: String {
    switch self {
    case .passed: "✓"
    case .failed: "✗"
    case .skipped: "-"
    }
  }
}
