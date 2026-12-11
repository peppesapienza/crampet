// swift-tools-version: 6.2

import PackageDescription

// What CrampetDriver compiles besides its XCUITest bundle: the /v1 wire types, the router and the
// loopback server it's served through. Apart from the hosts' packages, so the driver is all the
// Swift they need (docs/13-rust-rebuild.md). One module, with a name no module of packages/core
// has: Crampet.xcworkspace opens both until the cutover.
let package = Package(
  name: "CrampetDriverCore",
  platforms: [
    .macOS("15.0"),
    .iOS("18.0"),
  ],
  products: [
    .library(name: "CrampetDriverCore", targets: ["CrampetDriverCore"])
  ],
  dependencies: [
    .package(url: "https://github.com/apple/swift-nio", from: "2.103.0")
  ],
  targets: [
    .target(
      name: "CrampetDriverCore",
      dependencies: [
        .product(name: "NIOCore", package: "swift-nio"),
        .product(name: "NIOPosix", package: "swift-nio"),
        .product(name: "NIOHTTP1", package: "swift-nio"),
      ]),
    .testTarget(name: "CrampetDriverCoreTests", dependencies: ["CrampetDriverCore"]),
  ]
)
