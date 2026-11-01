import ArgumentParser
import CrampetDevice
import CrampetEngine
import CrampetPrimitives
import Foundation
import Testing

@testable import crampet

struct RunCommandTests {
  @Test
  func noOptionsIsAPlainRun() throws {
    #expect(try RunCommand.parse([]).request == RunRequest())
  }

  @Test
  func eachOptionMapsToTheRequest() throws {
    let command = try RunCommand.parse([
      "--flow", "auth.sign-in", "pay.delete-card", "--tag", "smoke", "--env", "local",
      "--var", "TEST_USER_EMAIL=qa@example.com", "QUERY=a=b", "--locale", "de-DE",
      "--device-id", "434520FE-6536-47E8-BAEF-84D1A8A00F6D", "--heal", "off", "--ci",
      "--artifacts-dir", "out",
    ])

    let request = command.request
    #expect(request.flows == ["auth.sign-in", "pay.delete-card"])
    #expect(request.tags == ["smoke"])
    #expect(request.environment == "local")
    #expect(request.variables == ["TEST_USER_EMAIL": "qa@example.com", "QUERY": "a=b"])
    #expect(request.locale == DeviceLocale(rawValue: "de_DE"))
    #expect(request.device == DeviceID("434520FE-6536-47E8-BAEF-84D1A8A00F6D"))
    #expect(request.heal == .off)
    #expect(request.trigger == .ci)
    #expect(
      request.artifactsDirectory
        == URL(filePath: FileManager.default.currentDirectoryPath, directoryHint: .isDirectory)
        .appending(path: "out", directoryHint: .isDirectory))
  }

  @Test
  func repeatedOptionsAddUpAndALaterVarWins() throws {
    let request = try RunCommand.parse([
      "--flow", "a", "--flow", "b", "--var", "NAME=first", "--var", "NAME=second", "EMPTY=",
    ]).request
    #expect(request.flows == ["a", "b"])
    #expect(request.variables == ["NAME": "second", "EMPTY": ""])
  }

  @Test
  func healModesParseAndEngineDecidesWhichRun() throws {
    #expect(try RunCommand.parse(["--heal", "propose"]).request.heal == .propose)
    #expect(try RunCommand.parse(["--heal", "auto"]).request.heal == .auto)
  }

  @Test(arguments: [
    ["--var", "NAME"], ["--var", "1NAME=x"], ["--var", "=x"], ["--locale", "German"],
    ["--heal", "sometimes"], ["--flow"], ["positional"],
  ])
  func rejectsMalformedArguments(_ arguments: [String]) {
    #expect(throws: (any Error).self) { _ = try RunCommand.parse(arguments) }
  }

  @Test
  func junitTakesAPathAgainstTheCurrentDirectory() throws {
    #expect(try RunCommand.parse([]).junitFile == nil)
    #expect(
      try RunCommand.parse(["--junit", "reports/crampet.xml"]).junitFile
        == URL(filePath: FileManager.default.currentDirectoryPath, directoryHint: .isDirectory)
        .appending(path: "reports/crampet.xml"))
    #expect(
      try RunCommand.parse(["--junit", "/tmp/crampet.xml"]).junitFile
        == URL(filePath: "/tmp/crampet.xml"))
    #expect(throws: (any Error).self) { _ = try RunCommand.parse(["--junit"]) }
  }

  @Test
  func aMalformedVarSaysWhy() {
    let message = RunCommand.message(
      for: catchError { _ = try RunCommand.parse(["--var", "1A=x"]) })
    #expect(message.contains("`1A` isn't a variable name"), "\(message)")
  }

  @Test
  func exitCodes() {
    #expect(
      CrampetCommand.exitCode(running: CrampetError(code: .buildFailed, message: "")) == ExitCode(2)
    )
    #expect(CrampetCommand.exitCode(running: CocoaError(.fileNoSuchFile)) == ExitCode(2))
    #expect(CrampetCommand.exitCode(running: ExitCode(1)) == ExitCode(1))
    #expect(CrampetCommand.exitCode(running: ExitCode(130)) == ExitCode(130))
    let usage = catchError { _ = try CrampetCommand.parseAsRoot(["run", "--locale", "German"]) }
    #expect(CrampetCommand.exitCode(running: usage) == .validationFailure)
    // Help is a command that throws when it runs.
    let help = catchError {
      var command = try CrampetCommand.parseAsRoot(["run", "--help"])
      try command.run()
    }
    #expect(CrampetCommand.exitCode(running: help) == .success)
  }

  private func catchError(_ body: () throws -> Void) -> any Error {
    do {
      try body()
    } catch {
      return error
    }
    return CrampetError(code: .internal, message: "didn't throw")
  }
}
