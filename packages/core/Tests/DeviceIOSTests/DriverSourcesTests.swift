import CrampetPrimitives
import Foundation
import Testing

@testable import CrampetDeviceIOS

/// `locateSources` over a temporary folder laid out like each install (D55): a Homebrew prefix, an
/// app bundle, a checkout and a folder named by `CRAMPET_DRIVER_SOURCES`, holding sources or, for
/// the two installs, built products (#138).
final class DriverSourcesTests {
  let root = FileManager.default.temporaryDirectory.resolvingSymlinksInPath().appending(
    path: "crampet-driver-sources-\(UUID())", directoryHint: .isDirectory)
  let files = FileManager.default

  var prefix: URL { root.appending(path: "homebrew/Cellar/crampet/0.1.0") }
  var brewBinary: URL { prefix.appending(path: "bin/crampet") }
  var brewSources: URL { prefix.appending(path: "share/crampet/driver") }
  var app: URL { root.appending(path: "Applications/Crampet.app/Contents") }
  var appBinary: URL { app.appending(path: "Helpers/crampet") }
  var appSources: URL { app.appending(path: "Resources/driver") }
  var checkout: URL { root.appending(path: "checkout") }
  var override: URL { root.appending(path: "override") }

  deinit {
    try? files.removeItem(at: root)
  }

  func makeSources(at folder: URL) throws {
    for path in [DriverBuild.manifest, "drivers/ios/CrampetDriver.xcodeproj/project.pbxproj"] {
      try folder.write("", to: path)
    }
    for source in DriverBuild.sourceFolders where source.hasPrefix("packages/") {
      try files.createDirectory(
        at: folder.appending(path: source), withIntermediateDirectories: true)
    }
  }

  func makeBinary(at url: URL) throws {
    try url.deletingLastPathComponent().write("", to: url.lastPathComponent)
  }

  func locate(executable: URL?, environment: [String: String] = [:]) throws
    -> DriverBuild.Sources
  {
    try DriverBuild.locateSources(
      executable: executable, environment: environment, checkout: checkout)
  }

  @Test func theEnvironmentVariableWinsOverEverything() throws {
    for folder in [override, brewSources, checkout] { try makeSources(at: folder) }
    try makeBinary(at: brewBinary)
    let found = try locate(
      executable: brewBinary, environment: ["CRAMPET_DRIVER_SOURCES": override.path])
    #expect(found.root.standardized.path == override.standardized.path)
    #expect(found.origin == .environment)
  }

  /// A quoted or env-file value reaches crampet with its `~` unexpanded.
  @Test func theEnvironmentVariableExpandsATilde() throws {
    let missing = "crampet-missing-\(UUID())"
    let error = #expect(throws: CrampetError.self) {
      try self.locate(executable: nil, environment: ["CRAMPET_DRIVER_SOURCES": "~/\(missing)"])
    }
    #expect(error?.message.contains("is \(NSHomeDirectory())/\(missing),") == true)
  }

  @Test func anEmptyEnvironmentVariableCountsAsUnset() throws {
    try makeSources(at: checkout)
    #expect(
      try locate(executable: nil, environment: ["CRAMPET_DRIVER_SOURCES": ""]).origin == .checkout)
  }

  /// A folder asked for by name never falls through to another.
  @Test func anEnvironmentVariableWithoutSourcesFails() throws {
    try makeSources(at: checkout)
    try files.createDirectory(at: override, withIntermediateDirectories: true)
    let error = #expect(throws: CrampetError.self) {
      try self.locate(executable: nil, environment: ["CRAMPET_DRIVER_SOURCES": self.override.path])
    }
    #expect(error?.code == .configInvalid)
    #expect(error?.message.contains("CRAMPET_DRIVER_SOURCES is \(override.path)") == true)
    #expect(
      error?.hint?.contains(
        "packages/core/Sources/Driver, packages/core/Sources/HTTP and packages/core/Sources/Primitives"
      ) == true)
    #expect(error?.hint?.contains("unset it") == true)
  }

  @Test func aHomebrewPrefixHasThemInShare() throws {
    for folder in [brewSources, checkout] { try makeSources(at: folder) }
    try makeBinary(at: brewBinary)
    let found = try locate(executable: brewBinary)
    #expect(found.root.path == brewSources.path)
    #expect(found.origin == .share)
  }

  /// `/opt/homebrew/bin/crampet` is a symlink into the Cellar, where `share/` is.
  @Test func theExecutablesSymlinksAreResolved() throws {
    try makeSources(at: brewSources)
    try makeBinary(at: brewBinary)
    let link = root.appending(path: "homebrew/bin/crampet")
    try files.createDirectory(
      at: link.deletingLastPathComponent(), withIntermediateDirectories: true)
    try files.createSymbolicLink(
      atPath: link.path, withDestinationPath: "../Cellar/crampet/0.1.0/bin/crampet")
    let found = try locate(executable: link)
    #expect(found.root.path == brewSources.path)
    #expect(found.origin == .share)
  }

  /// The app's `crampet`, run directly or through the "Install command-line tool" symlink.
  @Test func theAppBundleHasThemInResources() throws {
    for folder in [appSources, checkout] { try makeSources(at: folder) }
    try makeBinary(at: appBinary)
    let link = root.appending(path: "usr/local/bin/crampet")
    try files.createDirectory(
      at: link.deletingLastPathComponent(), withIntermediateDirectories: true)
    try files.createSymbolicLink(at: link, withDestinationURL: appBinary)
    for executable in [appBinary, link] {
      let found = try locate(executable: executable)
      #expect(found.root.path == appSources.path)
      #expect(found.origin == .appResources)
    }
  }

  /// Built products win over sources in the same folder.
  @Test(arguments: [false, true])
  func anInstallHasBuiltProducts(inTheApp: Bool) throws {
    let (binary, folder) = inTheApp ? (appBinary, appSources) : (brewBinary, brewSources)
    for folder in [folder, checkout] { try makeSources(at: folder) }
    try folder.makeDriverProducts()
    try makeBinary(at: binary)
    let found = try locate(executable: binary)
    #expect(found.origin == (inTheApp ? .appResources : .share))
    #expect(found.root.path == folder.path)
    #expect(found.products?.xctestrun == folder.appending(path: "CrampetDriver.xctestrun"))
  }

  /// An install with only sources still works: the fallback until #145 (D55).
  @Test func installedSourcesHaveNoProducts() throws {
    try makeSources(at: brewSources)
    try makeBinary(at: brewBinary)
    #expect(try locate(executable: brewBinary).products == nil)
  }

  /// An `.xctestrun` without the bundles it runs can't start a driver.
  @Test func productsWithoutTheirBundlesAreSkipped() throws {
    try makeSources(at: checkout)
    try brewSources.makeDriverProducts()
    try files.removeItem(at: brewSources.appending(path: DriverProducts.runner))
    try makeBinary(at: brewBinary)
    let found = try locate(executable: brewBinary)
    #expect(found.origin == .checkout)
    #expect(found.products == nil)
  }

  /// Built products are an install's: the override and the checkout always build from sources.
  @Test func theEnvironmentVariableTakesOnlySources() throws {
    try override.makeDriverProducts()
    let error = #expect(throws: CrampetError.self) {
      try self.locate(executable: nil, environment: ["CRAMPET_DRIVER_SOURCES": self.override.path])
    }
    #expect(error?.code == .configInvalid)
  }

  @Test func aCheckoutWithProductsOnlyIsntOne() throws {
    try checkout.makeDriverProducts()
    #expect(throws: CrampetError.self) { try self.locate(executable: nil) }
  }

  @Test func shareComesBeforeResources() throws {
    let bin = root.appending(path: "both/bin/crampet")
    try makeBinary(at: bin)
    try makeSources(at: root.appending(path: "both/share/crampet/driver"))
    try makeSources(at: root.appending(path: "both/Resources/driver"))
    #expect(try locate(executable: bin).origin == .share)
  }

  /// A folder that's there but incomplete isn't accepted: the next candidate is.
  @Test func anIncompleteCandidateIsSkipped() throws {
    try makeSources(at: checkout)
    try makeBinary(at: brewBinary)
    try makeSources(at: brewSources)
    try files.removeItem(at: brewSources.appending(path: "packages/core/Sources/Driver"))
    try brewSources.write("", to: "packages/core/Sources/Driver")
    let found = try locate(executable: brewBinary)
    #expect(found.origin == .checkout)
    #expect(found.root == checkout)
  }

  @Test func theCheckoutIsTheLastCandidate() throws {
    try makeSources(at: checkout)
    try makeBinary(at: brewBinary)
    let found = try locate(executable: brewBinary)
    #expect(found.origin == .checkout)
  }

  @Test func noCandidateFailsWithWhereItLookedAndAHint() throws {
    try makeBinary(at: brewBinary)
    let error = #expect(throws: CrampetError.self) {
      try self.locate(executable: self.brewBinary)
    }
    #expect(error?.code == .buildFailed)
    for looked in [brewSources, prefix.appending(path: "Resources/driver"), checkout] {
      #expect(error?.message.contains(looked.path(percentEncoded: false)) == true)
    }
    #expect(error?.hint?.contains("Set CRAMPET_DRIVER_SOURCES") == true)
  }

  /// A run reads the override from the Engine's environment, and keeps none of the rest, which may
  /// hold secrets.
  @Test func theLauncherKeepsOnlyTheOverride() {
    let launcher = XCUITestDriverLauncher(
      environment: ["CRAMPET_DRIVER_SOURCES": "/src", "SECRET_PASSWORD": "hunter2"])
    #expect(launcher.sourcesOverride == ["CRAMPET_DRIVER_SOURCES": "/src"])
  }

  /// `swift test` runs inside this checkout, which has the sources.
  @Test func byDefaultThisCheckoutHasThem() throws {
    let found = try DriverBuild.locateSources(environment: [:])
    #expect(found.origin == .checkout)
    #expect(found.root == DriverBuild.compiledCheckout)
    #expect(found.products == nil)
  }
}
