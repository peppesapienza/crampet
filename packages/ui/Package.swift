// swift-tools-version: 6.2

import PackageDescription

// The Mac app's UI (docs/adr/0014, docs/adr/0015). Module names are "Crampet" + folder name
// (docs/adr/0010). Features -> Workspace and DesignSystem -> core; DesignSystem never imports
// Engine or a domain module.

let package = Package(
  name: "CrampetUI",
  platforms: [.macOS("27.0")],
  products: [
    .library(name: "CrampetDesignSystem", targets: ["CrampetDesignSystem"]),
    .library(name: "CrampetWorkspace", targets: ["CrampetWorkspace"]),
    .library(name: "CrampetFeatures", targets: ["CrampetFeatures"]),
  ],
  dependencies: [
    .package(path: "../core")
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
        .product(name: "CrampetDevice", package: "core"),
        .product(name: "CrampetEngine", package: "core"),
        .product(name: "CrampetExecution", package: "core"),
        .product(name: "CrampetFlows", package: "core"),
        .product(name: "CrampetPrimitives", package: "core"),
        .product(name: "CrampetProjects", package: "core"),
      ],
      path: "Sources/Workspace"
    ),
    .target(
      name: "CrampetFeatures",
      dependencies: ["CrampetDesignSystem", "CrampetWorkspace"],
      path: "Sources/Features"
    ),
    .testTarget(
      name: "CrampetDesignSystemTests",
      dependencies: ["CrampetDesignSystem"],
      path: "Tests/DesignSystemTests"
    ),
    .testTarget(
      name: "CrampetWorkspaceTests",
      dependencies: [
        "CrampetWorkspace",
        .product(name: "CrampetDevice", package: "core"),
        .product(name: "CrampetEngine", package: "core"),
        .product(name: "CrampetExecution", package: "core"),
        .product(name: "CrampetFlows", package: "core"),
        .product(name: "CrampetPrimitives", package: "core"),
        .product(name: "CrampetProjects", package: "core"),
      ],
      path: "Tests/WorkspaceTests"
    ),
    // Writes the recorded sessions as the screens project them, for apps/prototype (ADR-0018).
    .testTarget(
      name: "CrampetFeaturesTests",
      dependencies: [
        "CrampetDesignSystem",
        "CrampetFeatures",
        "CrampetWorkspace",
        .product(name: "CrampetEngine", package: "core"),
        .product(name: "CrampetExecution", package: "core"),
        .product(name: "CrampetFlows", package: "core"),
        .product(name: "CrampetPrimitives", package: "core"),
        .product(name: "CrampetProjects", package: "core"),
      ],
      path: "Tests/FeaturesTests"
    ),
  ],
  swiftLanguageModes: [.v6]
)
