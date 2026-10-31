import ArgumentParser
import CrampetDevice
import CrampetEngine
import CrampetPrimitives
import Foundation
import Testing

@testable import crampet

struct DeviceCommandTests {
  // MARK: Options

  @Test
  func noOptionsIsADefaultRequest() throws {
    #expect(try DeviceCommand.parse([]).request == DeviceRequest())
  }

  @Test
  func eachOptionMapsToTheRequest() throws {
    let command = try DeviceCommand.parse([
      "--env", "local", "--locale", "de-DE", "--device-id", "434520FE",
      "--launch-arg", "-crampetSkipLogin", "--launch-arg", "-crampetDisableAnimations",
    ])
    #expect(
      command.request
        == DeviceRequest(
          device: DeviceID("434520FE"), locale: DeviceLocale(rawValue: "de_DE"),
          environment: "local",
          launchArguments: ["-crampetSkipLogin", "-crampetDisableAnimations"]))
  }

  @Test(arguments: [["--locale", "German"], ["--device-id"], ["positional"]])
  func rejectsMalformedArguments(_ arguments: [String]) {
    #expect(throws: (any Error).self) { _ = try DeviceCommand.parse(arguments) }
  }

  // MARK: Lines

  @Test
  func commandsAndBlankLines() throws {
    #expect(try DeviceInput(line: "") == .empty)
    #expect(try DeviceInput(line: "   ") == .empty)
    #expect(try DeviceInput(line: "quit") == .quit)
    #expect(try DeviceInput(line: " exit ") == .quit)
    #expect(try DeviceInput(line: "tools") == .tools)
    #expect(try DeviceInput(line: "help") == .help(tool: nil))
    #expect(try DeviceInput(line: "help tap") == .help(tool: "tap"))
  }

  @Test
  func aToolWithNoArgumentsOrJSONArguments() throws {
    #expect(try DeviceInput(line: "observe") == .call(tool: "observe", arguments: ""))
    #expect(
      try DeviceInput(line: #"tap {"ref": "e3"}"#)
        == .call(tool: "tap", arguments: #"{"ref": "e3"}"#))
    #expect(
      try DeviceInput(line: #"fill   {"ref":"e2","text":"two words"}"#)
        == .call(tool: "fill", arguments: #"{"ref":"e2","text":"two words"}"#))
  }

  @Test
  func nameValuePairsBecomeAJSONObject() throws {
    let input = try DeviceInput(line: "wait_for text=Home timeout_ms=500 settle=true ref=e12")
    guard case .call("wait_for", let arguments) = input else {
      Issue.record("\(input) isn't a call")
      return
    }
    let object = try #require(
      JSONSerialization.jsonObject(with: Data(arguments.utf8)) as? [String: Any])
    #expect(object["text"] as? String == "Home")
    #expect(object["timeout_ms"] as? Int == 500)
    #expect(object["settle"] as? Bool == true)
    // `e12` isn't a number, so it stays the string a ref is.
    #expect(object["ref"] as? String == "e12")
  }

  @Test(arguments: ["tap e3", "tap =x", "1tap", "tap-it", "{}"])
  func rejectsAMalformedLine(_ line: String) {
    #expect(throws: CrampetError.self) { _ = try DeviceInput(line: line) }
  }

  // MARK: Output

  @Test
  func theToolListGivesEachFirstSentence() {
    let tools = [
      DeviceWorkbench.Tool(
        name: "observe", description: "Returns the screen.\nMore.", inputSchema: "{}"),
      DeviceWorkbench.Tool(name: "tap", description: "Taps by\nref. Then.", inputSchema: "{}"),
    ]
    #expect(tools.listing == "observe  Returns the screen\ntap      Taps by ref")
  }

  @Test
  func helpNamesATool() throws {
    let tools = [DeviceWorkbench.Tool(name: "tap", description: "Taps.", inputSchema: "{S}")]
    #expect(try tools.help(for: "tap") == "Taps.\n{S}")
    #expect(throws: CrampetError.self) { _ = try tools.help(for: "nope") }
  }
}
