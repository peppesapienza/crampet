// swift-tools-version: 6.2

import PackageDescription

// Module names are always "Crampet" + folder name; folders under Sources/ and Tests/ stay unprefixed.
// Dependency rule: Primitives <- domain contexts <- adapters <- Engine <- app & CLI (docs/adr/0010).
// YAML (strict reading of Crampet's YAML files) is imported by Flows and Projects (docs/adr/0013).
// Infrastructure (Processes, HTTP) is imported only by adapters and Driver/Server (docs/adr/0011).

extension Target.Dependency {
  static let primitives: Self = "CrampetPrimitives"
  static let processes: Self = "CrampetProcesses"
  static let http: Self = "CrampetHTTP"
  static let yaml: Self = "CrampetYAML"
  static let flows: Self = "CrampetFlows"
  static let execution: Self = "CrampetExecution"
  static let authoring: Self = "CrampetAuthoring"
  static let healing: Self = "CrampetHealing"
  static let projects: Self = "CrampetProjects"
  static let device: Self = "CrampetDevice"
  static let driver: Self = "CrampetDriver"
  static let deviceIOS: Self = "CrampetDeviceIOS"
  static let agents: Self = "CrampetAgents"
  static let agentTools: Self = "CrampetAgentTools"
  static let persistence: Self = "CrampetPersistence"
  static let secrets: Self = "CrampetSecrets"
  static let engine: Self = "CrampetEngine"
  static let deviceTestSupport: Self = "CrampetDeviceTestSupport"

  static let yams: Self = .product(name: "Yams", package: "Yams")
  static let grdb: Self = .product(name: "GRDB", package: "GRDB.swift")
  static let mcpSDK: Self = .product(name: "MCP", package: "swift-sdk")
  static let subprocess: Self = .product(name: "Subprocess", package: "swift-subprocess")
  static let nioCore: Self = .product(name: "NIOCore", package: "swift-nio")
  static let nioPosix: Self = .product(name: "NIOPosix", package: "swift-nio")
  static let nioHTTP1: Self = .product(name: "NIOHTTP1", package: "swift-nio")
  static let argumentParser: Self = .product(
    name: "ArgumentParser", package: "swift-argument-parser")
}

extension Target {
  static func module(
    _ folder: String, dependencies: [Dependency] = [], resources: [Resource]? = nil
  ) -> Target {
    .target(
      name: "Crampet\(folder)", dependencies: dependencies, path: "Sources/\(folder)",
      resources: resources)
  }

  /// Fakes shared by several test targets; not a product, so clients never see it.
  static func testSupport(_ folder: String, dependencies: [Dependency]) -> Target {
    .target(
      name: "Crampet\(folder)TestSupport", dependencies: dependencies,
      path: "Tests/\(folder)TestSupport")
  }

  static func moduleTests(_ folder: String, dependencies: [Dependency]) -> Target {
    .testTarget(
      name: "Crampet\(folder)Tests", dependencies: dependencies, path: "Tests/\(folder)Tests")
  }
}

extension Product {
  static func module(_ folder: String) -> Product {
    .library(name: "Crampet\(folder)", targets: ["Crampet\(folder)"])
  }
}

let package = Package(
  name: "Crampet",
  platforms: [
    .macOS("27.0"),
    .iOS("18.0"),
  ],
  products: [
    .module("Engine"),
    .module("Primitives"),
    .module("Persistence"),
    .module("YAML"),
    .module("Processes"),
    .module("HTTP"),
    .module("Flows"),
    .module("Execution"),
    .module("Authoring"),
    .module("Healing"),
    .module("Projects"),
    .module("Device"),
    .module("DeviceIOS"),
    .module("Driver"),
    .module("Agents"),
    .module("AgentTools"),
    .executable(name: "crampet", targets: ["crampet"]),
  ],
  dependencies: [
    .package(url: "https://github.com/apple/swift-argument-parser", from: "1.8.2"),
    .package(url: "https://github.com/jpsim/Yams", from: "6.2.2"),
    .package(url: "https://github.com/groue/GRDB.swift", from: "7.11.1"),
    .package(url: "https://github.com/modelcontextprotocol/swift-sdk", from: "0.12.1"),
    .package(url: "https://github.com/swiftlang/swift-subprocess", from: "1.0.0"),
    .package(url: "https://github.com/apple/swift-nio", from: "2.103.0"),
  ],
  targets: [
    // Primitives
    .module("Primitives"),

    // Crampet's YAML files: strict reading, canonical writing (docs/adr/0013)
    .module("YAML", dependencies: [.primitives, .yams]),

    // Infrastructure (docs/adr/0011)
    .module("Processes", dependencies: [.primitives, .subprocess]),
    .module("HTTP", dependencies: [.nioCore, .nioPosix, .nioHTTP1]),

    // Published language
    .module("Driver", dependencies: [.primitives, .http]),

    // Domain contexts
    .module("Projects", dependencies: [.primitives, .yaml]),
    .module("Device", dependencies: [.primitives]),
    .module("Flows", dependencies: [.primitives, .yaml]),
    .module("Execution", dependencies: [.primitives, .flows, .device]),
    .module("Authoring", dependencies: [.primitives, .flows, .device, .execution]),
    .module("Healing", dependencies: [.primitives, .flows, .device, .execution]),

    // Adapters
    .module(
      "DeviceIOS", dependencies: [.primitives, .processes, .projects, .device, .driver]),
    .module(
      "Agents", dependencies: [.primitives, .processes, .flows, .device, .authoring, .healing],
      resources: [.copy("Prompts")]),
    .module("AgentTools", dependencies: [.primitives, .device, .projects, .http, .mcpSDK]),
    .module(
      "Persistence",
      dependencies: [.primitives, .flows, .device, .execution, .healing, .projects, .grdb]
    ),
    .module("Secrets", dependencies: [.primitives, .projects]),

    // Application
    .module(
      "Engine",
      dependencies: [
        .primitives, .driver, .projects, .device, .flows, .execution, .authoring,
        .healing, .deviceIOS, .agents, .agentTools, .persistence, .secrets,
      ]
    ),
    .executableTarget(
      name: "crampet",
      dependencies: [
        .primitives, .projects, .device, .flows, .execution, .persistence, .engine,
        .argumentParser,
      ]),

    // Tests
    .testSupport("Device", dependencies: [.primitives, .device]),
    .moduleTests("Primitives", dependencies: [.primitives]),
    .moduleTests("Processes", dependencies: [.primitives, .processes]),
    .moduleTests("HTTP", dependencies: [.http]),
    .moduleTests(
      "AgentTools",
      dependencies: [.primitives, .device, .deviceTestSupport, .agentTools, .mcpSDK]),
    .moduleTests("Agents", dependencies: [.primitives, .processes, .agents]),
    .moduleTests("Driver", dependencies: [.primitives, .http, .driver]),
    .moduleTests("Device", dependencies: [.primitives, .device, .deviceTestSupport]),
    .moduleTests("Flows", dependencies: [.primitives, .flows]),
    .moduleTests("Authoring", dependencies: [.primitives, .flows, .authoring]),
    .moduleTests("Projects", dependencies: [.primitives, .projects]),
    .moduleTests(
      "Engine",
      dependencies: [
        .primitives, .projects, .device, .deviceTestSupport, .flows, .execution, .deviceIOS,
        .agents, .persistence, .engine,
      ]),
    .moduleTests(
      "Execution", dependencies: [.primitives, .flows, .device, .execution, .projects, .secrets]),
    .moduleTests("Secrets", dependencies: [.primitives, .projects, .secrets]),
    .moduleTests(
      "Persistence",
      dependencies: [.primitives, .flows, .device, .execution, .projects, .persistence, .grdb]),
    // The CLI's parsing and exit codes; `crampet` is an executable, so it's named by hand.
    .testTarget(
      name: "CrampetCLITests",
      dependencies: [
        "crampet", .primitives, .device, .flows, .execution, .persistence, .engine,
        .argumentParser,
      ],
      path: "Tests/CLITests"),
    .moduleTests(
      "DeviceIOS",
      dependencies: [
        .primitives, .processes, .http, .projects, .device, .driver, .deviceIOS, .flows,
        .execution, .persistence, .secrets, .engine,
      ]),
  ]
)
