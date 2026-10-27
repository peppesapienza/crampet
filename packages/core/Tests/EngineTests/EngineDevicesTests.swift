import CrampetDevice
import Foundation
import Testing

@testable import CrampetEngine

struct EngineDevicesTests {
  @Test func listsTheSimulatorsARunCanPick() async throws {
    let (engine, _, _) = try await EngineRunTests.setUp()

    let simulators = try await engine.simulators()

    #expect(simulators == [FakeLifecycle.device])
  }
}
