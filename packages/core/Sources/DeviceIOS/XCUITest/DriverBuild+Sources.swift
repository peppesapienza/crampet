import CrampetPrimitives
import Foundation

extension DriverBuild {
  /// The folder CrampetDriver is in and why it was picked (D55; the layout is in
  /// docs/device-layer/ios.md, "Where the driver is"): sources laid out like the repo, which
  /// `DriverBuild` builds, or in an install the built `products`, used as they are (#138).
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
    /// What an install ships in `root`; `nil` for sources.
    public let products: DriverProducts?

    public init(root: URL, origin: Origin, products: DriverProducts? = nil) {
      self.root = root
      self.origin = origin
      self.products = products
    }
  }

  /// The environment variable that overrides where the driver's sources are.
  public static let sourcesVariable = "CRAMPET_DRIVER_SOURCES"

  /// The first of `Origin`'s candidates, in order, that has the driver (D55); a nil `executable`
  /// skips the two next to it. Those two take built products first, then sources (the fallback
  /// until #145, D55); the others take only sources.
  ///
  /// - Throws: `CONFIG_INVALID` when `CRAMPET_DRIVER_SOURCES` names a folder without them (it never
  ///   falls through to another), `BUILD_FAILED` when no candidate has the driver.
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
        let needed =
          [DriverBuild.manifest, DriverBuild.project] + DriverBuild.sourceFolders.dropFirst()
        throw CrampetError(
          code: .configInvalid,
          message: "\(sourcesVariable) is \(root.path), which doesn't hold CrampetDriver's sources",
          hint: """
            Point it at a Crampet checkout, or any folder with \(needed.listed), or unset it
            """)
      }
      return Sources(root: root, origin: .environment)
    }

    var candidates: [Sources] = []
    if let executable {
      let bin = executable.resolvingSymlinksInPath().deletingLastPathComponent()
      for (path, origin) in [
        ("share/crampet/driver", Sources.Origin.share), ("Resources/driver", .appResources),
      ] {
        let root = bin.appending(path: "../\(path)").standardized
        candidates.append(Sources(root: root, origin: origin, products: DriverProducts(in: root)))
      }
    }
    candidates.append(Sources(root: checkout, origin: .checkout))
    let found = candidates.first { $0.products != nil || $0.root.hasDriverSources }
    if let found { return found }

    let looked = candidates.map { "  \($0.root.path)" }
    throw CrampetError(
      code: .buildFailed,
      message: "CrampetDriver isn't in any of:\n" + looked.joined(separator: "\n"),
      hint: """
        Set \(sourcesVariable) to a Crampet checkout, or reinstall crampet: its package ships \
        the built driver in share/crampet/driver (Homebrew) or Contents/Resources/driver (the app)
        """)
  }

  /// The Crampet checkout this file was compiled in, whether or not it's still there.
  public static var compiledCheckout: URL {
    // packages/core/Sources/DeviceIOS/XCUITest/<this file> → the checkout.
    URL(filePath: #filePath).deletingLastPathComponent().deletingLastPathComponent()
      .deletingLastPathComponent().deletingLastPathComponent().deletingLastPathComponent()
      .deletingLastPathComponent()
  }
}

extension URL {
  fileprivate var hasDriverSources: Bool {
    appending(path: DriverBuild.manifest).exists && appending(path: DriverBuild.project).exists
      && DriverBuild.sourceFolders.allSatisfy { appending(path: $0).isFolder }
  }
}
