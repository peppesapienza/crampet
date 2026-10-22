import Foundation
import Testing

@testable import CrampetEngine

struct MachineSettingsTests {
  @Test func aMissingFileIsTheDefaults() throws {
    let file = try TestProjects.folder().appending(path: "settings.json")
    #expect(try MachineSettings(at: file) == MachineSettings())
  }

  @Test func updatingCreatesTheFileAndKeepsTheChange() throws {
    let file = try TestProjects.folder().appending(path: "store/settings.json")
    try MachineSettings.update(at: file) { $0.claudePath = "/usr/local/bin/claude" }
    #expect(try MachineSettings(at: file).claudePath == "/usr/local/bin/claude")
    try MachineSettings.update(at: file) { $0.claudePath = nil }
    #expect(try MachineSettings(at: file).claudePath == nil)
  }

  @Test func updatesFromSeveralTasksLeaveAReadableFile() async throws {
    let file = try TestProjects.folder().appending(path: "settings.json")
    try await withThrowingTaskGroup(of: Void.self) { group in
      for number in 0..<20 {
        group.addTask {
          try MachineSettings.update(at: file) { $0.claudePath = "/claude/\(number)" }
        }
      }
      try await group.waitForAll()
    }
    #expect(try MachineSettings(at: file).claudePath?.hasPrefix("/claude/") == true)
  }
}
