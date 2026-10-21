// swift-tools-version: 6.2

import Foundation
import PackageDescription

// SwiftPM names a path dependency after its directory: packages/core (ADR-0015).
let crampet = "core"

let package = Package(
  name: "DriverSpike",
  platforms: [.macOS("27.0")],
  dependencies: [
    .package(path: "../../packages/core")
  ],
  targets: [
    .executableTarget(
      name: "driver-spike",
      dependencies: [
        .product(name: "CrampetDevice", package: crampet),
        .product(name: "CrampetDeviceIOS", package: crampet),
        .product(name: "CrampetProcesses", package: crampet),
        .product(name: "CrampetDriver", package: crampet),
        .product(name: "CrampetPrimitives", package: crampet),
      ]
    )
  ]
)
