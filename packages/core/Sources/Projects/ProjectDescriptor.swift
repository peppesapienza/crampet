import CrampetPrimitives

/// What `ProjectInspector` found in a project's folder: the kind of app, why it thinks so, and the
/// apps Crampet could build and run from it. An unsupported kind is a finding, not an error:
/// `crampet inspect` prints it, and `checkSupported()` turns it into one for `crampet init`.
public struct ProjectDescriptor: Sendable, Hashable {
  public let kind: ProjectKind
  /// What the inspector saw, in the order it looked: `found SampleApp.xcodeproj`,
  /// `package.json depends on react-native`, `scheme SampleApp builds SampleApp (…)`.
  public let evidence: [String]
  /// Every app a scheme builds, in container and scheme order; empty unless `kind` is supported.
  public let targets: [AppTarget]

  public init(kind: ProjectKind, evidence: [String], targets: [AppTarget] = []) {
    self.kind = kind
    self.evidence = evidence
    self.targets = targets
  }

  /// Whether Crampet can test this kind of project; v1 tests native iOS apps only.
  public var supported: Bool { kind.isSupported }

  /// - Throws: `PROJECT_UNSUPPORTED` when Crampet can't test this kind of project, or no scheme
  ///   builds an iOS app.
  public func checkSupported() throws(CrampetError) {
    guard supported else {
      throw CrampetError(
        code: .projectUnsupported, message: kind.unsupportedMessage,
        hint: """
          Crampet tests native iOS apps for now: point it at a folder with the app's \
          .xcodeproj or .xcworkspace.
          """)
    }
    guard !targets.isEmpty else {
      throw CrampetError(
        code: .projectUnsupported, message: "No scheme builds an iOS app",
        hint: """
          Share the app's scheme in Xcode (Product › Scheme › Manage Schemes…) so \
          `xcodebuild -list` sees it.
          """)
    }
  }
}

/// The stack a project is built with. Only `iosNative` is supported in v1; the others are
/// recognised so Crampet can say why it can't test them (docs/02-architecture.md §7).
public enum ProjectKind: String, Sendable, Hashable, CaseIterable {
  case iosNative
  case reactNative
  case expo
  case flutter
  case androidNative
  /// A web app, or one in a native shell (Capacitor, Cordova).
  case web
  case unknown

  public var isSupported: Bool { self == .iosNative }

  /// What `crampet inspect` and the app call the kind.
  public var title: String {
    switch self {
    case .iosNative: "Native iOS app"
    case .reactNative: "React Native app"
    case .expo: "Expo app"
    case .flutter: "Flutter app"
    case .androidNative: "Native Android app"
    case .web: "Web app"
    case .unknown: "Unknown"
    }
  }

  var unsupportedMessage: String {
    switch self {
    case .iosNative: "This is a native iOS project"
    case .reactNative: "This is a React Native project, which Crampet doesn't support yet"
    case .expo: "This is an Expo project, which Crampet doesn't support yet"
    case .flutter: "This is a Flutter project, which Crampet doesn't support yet"
    case .androidNative: "This is an Android project, which Crampet doesn't support yet"
    case .web: "This is a web project, which Crampet doesn't support"
    case .unknown: "No Xcode project or workspace found"
    }
  }
}

/// An app Crampet can build and run, per platform. `BuildStrategy` builds one; `crampet init`
/// writes the chosen one to `crampet.yaml`'s `targets`.
public enum AppTarget: Sendable, Hashable {
  case ios(ProjectConfig.IOSTarget)

  public var platform: Platform {
    switch self {
    case .ios: .ios
    }
  }

  /// What the app installs and launches as: the bundle id on iOS.
  public var appID: String {
    switch self {
    case .ios(let ios): ios.bundleID
    }
  }
}

extension AppTarget: CustomStringConvertible {
  /// `` scheme `App` in App.xcodeproj: com.example.app (Debug) ``.
  public var description: String {
    switch self {
    case .ios(let ios):
      "scheme `\(ios.scheme)` in \(ios.container.path): \(ios.bundleID) (\(ios.configuration))"
    }
  }

  fileprivate func matches(scheme: String?, bundleID: String?) -> Bool {
    switch self {
    case .ios(let ios):
      (scheme.map { $0 == ios.scheme } ?? true) && (bundleID.map { $0 == ios.bundleID } ?? true)
    }
  }
}

extension ProjectDescriptor {
  /// The one target `crampet init` writes: the only one, or the one with this scheme and bundle id
  /// (either is enough when it's the only match).
  ///
  /// - Throws: As `checkSupported()`; `INVALID_ARGS`, listing the targets, when none or several
  ///   match.
  public func target(scheme: String? = nil, bundleID: String? = nil) throws -> AppTarget {
    try checkSupported()
    let matches = targets.filter { $0.matches(scheme: scheme, bundleID: bundleID) }
    if matches.count == 1 { return matches[0] }
    let listed = (matches.isEmpty ? targets : matches).map(\.description)
      .joined(separator: "; ")
    let message =
      if matches.isEmpty {
        // Only a scheme or a bundle id can rule out every target.
        "No app here has "
          + [scheme.map { "scheme `\($0)`" }, bundleID.map { "bundle id `\($0)`" }]
          .compactMap(\.self).joined(separator: " and ")
      } else {
        "\(matches.count) apps can be tested here"
      }
    throw CrampetError(
      code: .invalidArguments, message: message,
      hint: "Choose one by its scheme, and its bundle id if the scheme builds several: \(listed)")
  }
}
