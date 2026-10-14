import CrampetDevice
import CrampetExecution
import CrampetPrimitives
import CrampetProjects
import Testing

@testable import CrampetEngine

/// The runner's and the device's inputs come from `crampet.yaml`.
struct ProjectConfigMappingTests {
  @Test func runnerInputsComeFromTheConfig() throws {
    let config = try ProjectConfig(
      yaml: """
        crampet: 0
        project: { id: 3F2504E0-4F89-41D3-9A0C-0305E82C3301 }
        targets:
          ios: { project: App.xcodeproj, scheme: App, bundleId: com.example.app }
        defaults: { timeoutMs: 2500 }
        interruptions:
          - title: "Enjoying App?"
            buttons: ["Not Now", "Rate"]
            press: "Not Now"
        evidence: { screenshots: every-step }
        """)

    let configuration = Runner.Configuration(config)

    #expect(configuration.defaultTimeout == .milliseconds(2500))
    #expect(
      configuration.interruptions == [
        Interruption(title: "Enjoying App?", buttons: ["Not Now", "Rate"], press: "Not Now")
      ])
    #expect(configuration.screenshots == .everyStep)
  }

  @Test func defaultRunnerInputsMatchTheRunners() throws {
    let config = try ProjectConfig(
      id: "3F2504E0-4F89-41D3-9A0C-0305E82C3301",
      targets: .init(ios: .init(container: .project("App.xcodeproj"), scheme: "App", bundleID: "a"))
    )

    let configuration = Runner.Configuration(config)
    let runners = Runner.Configuration()

    #expect(configuration.defaultTimeout == runners.defaultTimeout)
    #expect(configuration.interruptions == runners.interruptions)
    #expect(configuration.screenshots == runners.screenshots)
  }

  @Test func deviceSpecComesFromTheConfig() throws {
    let spec = try DeviceSpec(
      iOS: .init(locale: "de_DE", ios: .init(model: "iPhone 17", runtime: "27.0")))

    #expect(
      spec
        == DeviceSpec(
          name: "iPhone 17", osVersion: OSVersion("27.0"), locale: .init(rawValue: "de_DE")!))
    #expect(try DeviceSpec(iOS: .init()) == nil)
    #expect(try DeviceSpec(iOS: .init(ios: .init(model: "iPhone 17")))?.locale == .standard)
  }

  @Test(arguments: [
    ProjectConfig.Device(locale: "German", ios: .init(model: "iPhone 17")),
    ProjectConfig.Device(ios: .init(model: "iPhone 17", runtime: "latest")),
  ])
  func refusesADeviceItCantPin(_ device: ProjectConfig.Device) {
    #expect {
      try DeviceSpec(iOS: device)
    } throws: { error in
      (error as? CrampetError)?.code == .configInvalid
    }
  }
}
