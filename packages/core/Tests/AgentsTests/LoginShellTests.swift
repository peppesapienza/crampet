import CrampetProcesses
import Foundation
import Testing

@testable import CrampetAgents

/// Reading the login shell's agent variables (ADR-0017).
struct LoginShellTests {
  @Test func onlyAgentVariablesAfterTheMarkerAreKept() {
    let output =
      "Welcome! AWS_REGION=printed-by-the-profile\n\(LoginShell.marker)"
      + "AWS_REGION=eu-west-1\0ANTHROPIC_API_KEY=sk=with=equals\0GITHUB_TOKEN=x\0PATH=/bin\0"
    #expect(
      LoginShell.agentVariables(in: output)
        == ["AWS_REGION": "eu-west-1", "ANTHROPIC_API_KEY": "sk=with=equals"])
  }

  @Test func noMarkerIsNoVariables() {
    #expect(LoginShell.agentVariables(in: "ANTHROPIC_API_KEY=sk\0").isEmpty)
  }

  @Test func aRealShellIsReadOnceUntilRefreshed() async throws {
    let home = FileManager.default.temporaryDirectory.appending(
      path: "crampet-shell-\(UUID().uuidString)", directoryHint: .isDirectory)
    try FileManager.default.createDirectory(at: home, withIntermediateDirectories: true)
    defer { try? FileManager.default.removeItem(at: home) }
    let profile = home.appending(path: ".profile")
    try Data("export AWS_REGION=eu-west-1\nexport OTHER=x\n".utf8).write(to: profile)
    let shell = LoginShell(environment: [
      "SHELL": "/bin/sh", "HOME": home.path, "PATH": "/usr/bin:/bin",
    ])
    #expect(await shell.agentVariables(refresh: false) == ["AWS_REGION": "eu-west-1"])

    try Data("export AWS_REGION=us-east-1\n".utf8).write(to: profile)
    #expect(await shell.agentVariables(refresh: false) == ["AWS_REGION": "eu-west-1"])
    #expect(await shell.agentVariables(refresh: true) == ["AWS_REGION": "us-east-1"])
  }

  @Test func aCIJobsShellIsntRead() async {
    let shell = LoginShell(environment: ["SHELL": "/bin/sh", "CI": "true"])
    #expect(await shell.agentVariables(refresh: false).isEmpty)
  }
}
