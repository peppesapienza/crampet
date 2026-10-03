// swift-tools-version: 6.2

import PackageDescription

let package = Package(
  name: "DriverSpike",
  platforms: [.macOS("27.0")],
  dependencies: [
    .package(path: "../..")
  ],
  targets: [
    .executableTarget(
      name: "driver-spike",
      dependencies: [
        .product(name: "CrampetDevice", package: "Crampet"),
        .product(name: "CrampetDeviceIOS", package: "Crampet"),
        .product(name: "CrampetProcesses", package: "Crampet"),
        .product(name: "CrampetDriver", package: "Crampet"),
        .product(name: "CrampetPrimitives", package: "Crampet"),
      ]
    )
  ]
)
