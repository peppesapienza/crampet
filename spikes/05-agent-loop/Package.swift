// swift-tools-version: 6.2

import Foundation
import PackageDescription

// SwiftPM names a path dependency after its directory, which is "Crampet" in the main checkout but
// differs in a git worktree.
let crampet = URL(fileURLWithPath: #filePath)
  .deletingLastPathComponent().deletingLastPathComponent().deletingLastPathComponent()
  .lastPathComponent

let package = Package(
  name: "AgentLoopSpike",
  platforms: [.macOS("27.0")],
  dependencies: [
    .package(path: "../..")
  ],
  targets: [
    .executableTarget(
      name: "agent-loop-spike",
      dependencies: [
        .product(name: "CrampetAgents", package: crampet),
        .product(name: "CrampetAgentTools", package: crampet),
        .product(name: "CrampetDevice", package: crampet),
        .product(name: "CrampetDeviceIOS", package: crampet),
        .product(name: "CrampetDriver", package: crampet),
        .product(name: "CrampetPrimitives", package: crampet),
        .product(name: "CrampetProcesses", package: crampet),
      ]
    )
  ]
)
