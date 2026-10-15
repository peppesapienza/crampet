import CrampetPrimitives
import CrampetProjects
import Foundation
import Testing

@testable import CrampetDeviceIOS
@testable import CrampetProcesses

struct XcodebuildProjectReaderTests {
  let root = URL(filePath: "/repo", directoryHint: .isDirectory)

  @Test func schemesOfAProject() async throws {
    let runner = FakeProcessRunner { _ in
      .init(
        stdout: """
          { "project" : { "configurations" : ["Debug", "Release"], "name" : "App",
            "schemes" : ["App", "App Staging"], "targets" : ["App", "AppTests"] } }
          """)
    }
    let schemes = try await XcodebuildProjectReader(runner: runner)
      .schemes(in: .project("ios/App.xcodeproj"), root: root)

    #expect(schemes == ["App", "App Staging"])
    #expect(
      runner.xcrunArguments == [
        ["xcodebuild", "-list", "-json", "-project", "/repo/ios/App.xcodeproj"]
      ])
  }

  @Test func schemesOfAWorkspace() async throws {
    let runner = FakeProcessRunner { _ in
      .init(stdout: #"{ "workspace" : { "name" : "App", "schemes" : ["App", "Pods-App"] } }"#)
    }
    let schemes = try await XcodebuildProjectReader(runner: runner)
      .schemes(in: .workspace("App.xcworkspace"), root: root)

    #expect(schemes == ["App", "Pods-App"])
    #expect(runner.xcrunArguments.first?.suffix(2) == ["-workspace", "/repo/App.xcworkspace"])
  }

  @Test func appsAreTheSchemesIOSApplications() async throws {
    let runner = FakeProcessRunner { _ in .init(stdout: Self.buildSettings) }
    let apps = try await XcodebuildProjectReader(runner: runner)
      .apps(of: "App", in: .project("App.xcodeproj"), root: root)

    #expect(
      apps == [XcodeApp(target: "App", bundleID: "com.example.app", configuration: "Debug")])
    #expect(
      runner.xcrunArguments == [
        [
          "xcodebuild", "-showBuildSettings", "-json", "-sdk", "iphonesimulator",
          "-skipPackageUpdates",
          "-scheme", "App",
          "-project", "/repo/App.xcodeproj",
        ]
      ])
  }

  @Test func unexpectedOutputIsProcessFailed() async throws {
    let runner = FakeProcessRunner { _ in .init(stdout: "Information about project \"App\":") }
    let error = await #expect(throws: CrampetError.self) {
      try await XcodebuildProjectReader(runner: runner)
        .schemes(in: .project("App.xcodeproj"), root: root)
    }
    #expect(error?.code == .processFailed)
    #expect(error?.message.contains("App.xcodeproj") == true)
  }

  @Test func missingXcodeIsToolchainMissing() async throws {
    let runner = FakeProcessRunner { _ in
      .init(
        exitCode: 1,
        stderr: """
          xcode-select: error: tool 'xcodebuild' requires Xcode, but active developer \
          directory '/Library/Developer/CommandLineTools' is a command line tools instance
          """)
    }
    let error = await #expect(throws: CrampetError.self) {
      try await XcodebuildProjectReader(runner: runner)
        .apps(of: "App", in: .project("App.xcodeproj"), root: root)
    }
    #expect(error?.code == .toolchainMissing)
    #expect(error?.hint != nil)
  }

  @Test func otherFailuresStayProcessFailed() async throws {
    let runner = FakeProcessRunner { _ in
      .init(exitCode: 66, stderr: "xcodebuild: error: 'App.xcodeproj' does not exist.")
    }
    let error = await #expect(throws: CrampetError.self) {
      try await XcodebuildProjectReader(runner: runner)
        .schemes(in: .project("App.xcodeproj"), root: root)
    }
    #expect(error?.code == .processFailed)
  }

  /// The app, its tests, a framework, a widget, a macOS-only app and an app without a bundle id.
  static let buildSettings = """
    [
      { "action" : "build", "target" : "App", "buildSettings" : {
          "CONFIGURATION" : "Debug", "PRODUCT_BUNDLE_IDENTIFIER" : "com.example.app",
          "PRODUCT_TYPE" : "com.apple.product-type.application",
          "SUPPORTED_PLATFORMS" : "iphoneos iphonesimulator", "WRAPPER_EXTENSION" : "app" } },
      { "action" : "build", "target" : "AppUITests", "buildSettings" : {
          "CONFIGURATION" : "Debug", "PRODUCT_BUNDLE_IDENTIFIER" : "com.example.app.uitests",
          "PRODUCT_TYPE" : "com.apple.product-type.bundle.ui-testing",
          "SUPPORTED_PLATFORMS" : "iphoneos iphonesimulator" } },
      { "action" : "build", "target" : "Kit", "buildSettings" : {
          "CONFIGURATION" : "Debug", "PRODUCT_BUNDLE_IDENTIFIER" : "com.example.kit",
          "PRODUCT_TYPE" : "com.apple.product-type.framework",
          "SUPPORTED_PLATFORMS" : "iphoneos iphonesimulator" } },
      { "action" : "build", "target" : "Widget", "buildSettings" : {
          "CONFIGURATION" : "Debug", "PRODUCT_BUNDLE_IDENTIFIER" : "com.example.app.widget",
          "PRODUCT_TYPE" : "com.apple.product-type.app-extension",
          "SUPPORTED_PLATFORMS" : "iphoneos iphonesimulator" } },
      { "action" : "build", "target" : "MacApp", "buildSettings" : {
          "CONFIGURATION" : "Debug", "PRODUCT_BUNDLE_IDENTIFIER" : "com.example.mac",
          "PRODUCT_TYPE" : "com.apple.product-type.application", "SUPPORTED_PLATFORMS" : "macosx" } },
      { "action" : "build", "target" : "Unnamed", "buildSettings" : {
          "CONFIGURATION" : "Debug", "PRODUCT_TYPE" : "com.apple.product-type.application",
          "SUPPORTED_PLATFORMS" : "iphoneos iphonesimulator" } }
    ]
    """
}

/// Real `xcodebuild` on the fixture app: no simulator, but it needs Xcode, so it's gated like the
/// simulator suites.
///
///     CRAMPET_E2E=1 swift test --filter XcodebuildProjectReaderE2ETests
@Suite(.enabled(if: e2eEnabled))
struct XcodebuildProjectReaderE2ETests {
  @Test func inspectsTheFixtureApp() async throws {
    let root = E2E.repo.appending(path: "fixtures/sample-ios-app", directoryHint: .isDirectory)

    let descriptor = try await ProjectInspector(xcode: XcodebuildProjectReader()).inspect(root)

    #expect(descriptor.kind == .iosNative)
    #expect(
      descriptor.targets == [
        .ios(
          .init(
            container: .project("SampleApp.xcodeproj"), scheme: "SampleApp",
            configuration: "Debug", bundleID: E2E.appID))
      ])
    try descriptor.checkSupported()
  }
}
