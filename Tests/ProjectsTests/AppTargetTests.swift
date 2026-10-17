import CrampetPrimitives
import CrampetProjects
import Testing

/// Picking the target `crampet init` writes, and the one a build of a platform uses.
struct AppTargetTests {
  static func target(_ scheme: String, _ bundleID: String) -> AppTarget {
    .ios(.init(container: .project("App.xcodeproj"), scheme: scheme, bundleID: bundleID))
  }

  static let app = target("App", "com.example.app")
  static let widgets = target("App", "com.example.app.widgets")
  static let staging = target("App Staging", "com.example.app.staging")
  static let descriptor = ProjectDescriptor(
    kind: .iosNative, evidence: [], targets: [app, widgets, staging])

  @Test func theOnlyTargetNeedsNoChoice() throws {
    let descriptor = ProjectDescriptor(kind: .iosNative, evidence: [], targets: [Self.staging])
    #expect(try descriptor.target() == Self.staging)
  }

  @Test func aSchemeOrABundleIDPicksTheOnlyMatch() throws {
    #expect(try Self.descriptor.target(scheme: "App Staging") == Self.staging)
    #expect(try Self.descriptor.target(bundleID: "com.example.app.widgets") == Self.widgets)
    #expect(try Self.descriptor.target(scheme: "App", bundleID: "com.example.app") == Self.app)
  }

  @Test func severalMatchesAreListed() throws {
    let error = try #require(throws: CrampetError.self) {
      try Self.descriptor.target(scheme: "App")
    }
    #expect(error.code == .invalidArguments)
    #expect(error.message == "2 apps can be tested here")
    #expect(
      error.hint
        == """
        Choose one by its scheme, and its bundle id if the scheme builds several: \
        scheme `App` in App.xcodeproj: com.example.app (Debug); \
        scheme `App` in App.xcodeproj: com.example.app.widgets (Debug)
        """)
  }

  @Test func noMatchListsEveryTarget() throws {
    let error = try #require(throws: CrampetError.self) {
      try Self.descriptor.target(scheme: "App", bundleID: "com.example.other")
    }
    #expect(error.message == "No app here has scheme `App` and bundle id `com.example.other`")
    #expect(
      error.hint?.hasSuffix(
        "scheme `App Staging` in App.xcodeproj: com.example.app.staging (Debug)")
        == true)
  }

  @Test func anUnsupportedProjectHasNoTarget() throws {
    let error = try #require(throws: CrampetError.self) {
      try ProjectDescriptor(kind: .flutter, evidence: []).target()
    }
    #expect(error.code == .projectUnsupported)
  }

  @Test func aConfigsTargetForAPlatform() throws {
    let ios = ProjectConfig.IOSTarget(
      container: .workspace("App.xcworkspace"), scheme: "App", bundleID: "com.example.app")
    let targets = ProjectConfig.Targets(ios: ios)

    #expect(try targets.target(for: .ios) == .ios(ios))
    let error = try #require(throws: CrampetError.self) { try targets.target(for: .web) }
    #expect(error.code == .unsupported)
    #expect(error.message == "crampet.yaml has no web target")
    #expect(error.hint == "Its targets are for ios")
  }
}
