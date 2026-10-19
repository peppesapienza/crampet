import CrampetPrimitives
import Foundation

extension DriverBuild {
  /// A folder holding CrampetDriver's sources, laid out like the repo, and why it was picked
  /// (D55; the layout is in docs/device-layer/ios.md, "Where the driver is"). Installs will ship
  /// built products instead, which this lookup doesn't recognise yet (#138).
  public struct Sources: Sendable, Hashable {
    public enum Origin: Sendable, Hashable {
      /// `CRAMPET_DRIVER_SOURCES`.
      case environment
      /// `../share/crampet/driver` next to the executable: a Homebrew-style prefix (#138).
      case share
      /// `../Resources/driver` next to the executable: the app bundle's copy (#138).
      case appResources
      /// The checkout `crampet` was compiled in (`swift run`).
      case checkout
    }

    public let root: URL
    public let origin: Origin

    public init(root: URL, origin: Origin) {
      self.root = root
      self.origin = origin
    }
  }

  /// The environment variable that overrides where the driver's sources are.
  public static let sourcesVariable = "CRAMPET_DRIVER_SOURCES"

  /// The root of the sources `locateSources()` finds, which `DriverBuild(sourceRoot:)` takes.
  public static func defaultSourceRoot() throws -> URL {
    try locateSources().root
  }

  /// The first of `Origin`'s candidates, in order, that has the sources (D55); a nil `executable`
  /// skips the two next to it.
  ///
  /// - Throws: `CONFIG_INVALID` when `CRAMPET_DRIVER_SOURCES` names a folder without them (it never
  ///   falls through to another), `BUILD_FAILED` when no candidate has them.
  public static func locateSources(
    executable: URL? = Bundle.main.executableURL,
    environment: [String: String] = ProcessInfo.processInfo.environment,
    checkout: URL = compiledCheckout
  ) throws -> Sources {
    if let path = environment[sourcesVariable], !path.isEmpty {
      // `~` too: a quoted or env-file value reaches us unexpanded.
      let expanded = (path as NSString).expandingTildeInPath
      let root = URL(filePath: expanded, directoryHint: .isDirectory).absoluteURL.standardized
      guard root.hasDriverSources else {
        throw CrampetError(
          code: .configInvalid,
          message: "\(sourcesVariable) is \(root.path), which doesn't hold CrampetDriver's sources",
          hint: """
            Point it at a Crampet checkout, or any folder with Package.swift, \
            drivers/ios/CrampetDriver.xcodeproj and Sources/Driver, or unset it
            """)
      }
      return Sources(root: root, origin: .environment)
    }

    var candidates: [Sources] = []
    if let executable {
      let bin = executable.resolvingSymlinksInPath().deletingLastPathComponent()
      candidates += [
        Sources(root: bin.appending(path: "../share/crampet/driver").standardized, origin: .share),
        Sources(
          root: bin.appending(path: "../Resources/driver").standardized, origin: .appResources),
      ]
    }
    candidates.append(Sources(root: checkout, origin: .checkout))
    if let found = candidates.first(where: \.root.hasDriverSources) { return found }

    let looked = candidates.map { "  \($0.root.path)" }
    throw CrampetError(
      code: .buildFailed,
      message: "CrampetDriver's sources aren't in any of:\n" + looked.joined(separator: "\n"),
      hint: """
        Set \(sourcesVariable) to a Crampet checkout, or reinstall crampet: its package ships \
        them in share/crampet/driver (Homebrew) or Contents/Resources/driver (the app)
        """)
  }

  /// The Crampet checkout this file was compiled in, whether or not it's still there.
  public static var compiledCheckout: URL {
    // Sources/DeviceIOS/XCUITest/<this file> → the checkout.
    URL(filePath: #filePath).deletingLastPathComponent().deletingLastPathComponent()
      .deletingLastPathComponent().deletingLastPathComponent()
  }
}

extension URL {
  fileprivate var hasDriverSources: Bool {
    appending(path: DriverBuild.manifest).exists && appending(path: DriverBuild.project).exists
      && DriverBuild.sourceFolders.allSatisfy { appending(path: $0).isFolder }
  }
}
