// swift-tools-version: 6.2

import Foundation
import PackageDescription

// SwiftPM names a path dependency after its directory: packages/core (ADR-0015).
let crampet = "core"

let package = Package(
  name: "ClaudeCodeSpike",
  platforms: [.macOS("27.0")],
  dependencies: [
    .package(path: "../../packages/core")
  ],
  targets: [
    .executableTarget(
      name: "claude-code-spike",
      dependencies: [
        .product(name: "CrampetAgents", package: crampet),
        .product(name: "CrampetAgentTools", package: crampet),
        .product(name: "CrampetPrimitives", package: crampet),
        .product(name: "CrampetProcesses", package: crampet),
      ]
    )
  ]
)
