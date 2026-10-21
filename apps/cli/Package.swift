// swift-tools-version: 6.2

import PackageDescription

// The `crampet` CLI (docs/adr/0015): a thin front-end over Engine, like the Mac app (boundary 1).
// It uses core's products only; module names are "Crampet" + folder name (docs/adr/0010).

extension Target.Dependency {
  static func core(_ module: String) -> Self {
    .product(name: "Crampet\(module)", package: "core")
  }

  static let argumentParser: Self = .product(
    name: "ArgumentParser", package: "swift-argument-parser")
}

let package = Package(
  name: "CrampetCLI",
  platforms: [.macOS("27.0")],
  products: [
    .executable(name: "crampet", targets: ["crampet"])
  ],
  dependencies: [
    .package(path: "../../packages/core"),
    .package(url: "https://github.com/apple/swift-argument-parser", from: "1.8.2"),
  ],
  targets: [
    .executableTarget(
      name: "crampet",
      dependencies: [
        .core("Primitives"), .core("Projects"), .core("Device"), .core("Flows"),
        .core("Execution"), .core("Engine"), .argumentParser,
      ],
      path: "Sources/crampet"),
    // The CLI's parsing and exit codes; `crampet` is an executable, so it's named by hand.
    .testTarget(
      name: "CrampetCLITests",
      dependencies: [
        "crampet", .core("Primitives"), .core("Device"), .core("Flows"), .core("Execution"),
        .core("Engine"), .argumentParser,
      ],
      path: "Tests/CLITests"),
  ],
  swiftLanguageModes: [.v6]
)
