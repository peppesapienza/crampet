// swift-tools-version: 6.2

import PackageDescription

// The Mac app's UI (docs/adr/0014). Module names are "Crampet" + folder name (docs/adr/0010).
// Features -> Workspace and DesignSystem -> the root package; DesignSystem never imports Engine
// or a domain module.

let package = Package(
  name: "CrampetMac",
  platforms: [.macOS("27.0")],
  products: [
    .library(name: "CrampetDesignSystem", targets: ["CrampetDesignSystem"]),
    .library(name: "CrampetWorkspace", targets: ["CrampetWorkspace"]),
    .library(name: "CrampetFeatures", targets: ["CrampetFeatures"]),
  ],
  dependencies: [
    .package(name: "Crampet", path: "../..")
  ],
  targets: [
    .target(
      name: "CrampetDesignSystem",
      path: "Sources/DesignSystem",
      resources: [.process("Resources")]
    ),
    .target(
      name: "CrampetWorkspace",
      dependencies: [
        .product(name: "CrampetEngine", package: "Crampet"),
        .product(name: "CrampetExecution", package: "Crampet"),
        .product(name: "CrampetFlows", package: "Crampet"),
        .product(name: "CrampetPersistence", package: "Crampet"),
        .product(name: "CrampetPrimitives", package: "Crampet"),
        .product(name: "CrampetProjects", package: "Crampet"),
      ],
      path: "Sources/Workspace"
    ),
    .target(
      name: "CrampetFeatures",
      dependencies: ["CrampetDesignSystem", "CrampetWorkspace"],
      path: "Sources/Features"
    ),
    .testTarget(
      name: "CrampetWorkspaceTests",
      dependencies: [
        "CrampetWorkspace",
        .product(name: "CrampetEngine", package: "Crampet"),
        .product(name: "CrampetExecution", package: "Crampet"),
        .product(name: "CrampetFlows", package: "Crampet"),
        .product(name: "CrampetPersistence", package: "Crampet"),
        .product(name: "CrampetPrimitives", package: "Crampet"),
      ],
      path: "Tests/WorkspaceTests"
    ),
  ],
  swiftLanguageModes: [.v6]
)
